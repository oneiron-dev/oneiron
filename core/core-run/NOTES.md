# core-run: the builder's notes (notion 16, Run)

Three numbers now (the fan-out, the mends after the second reading of audit M33; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-run`, on the builders' host, other builders on the machine): `cargo check -p core-run` after a warm one-line edit **0.49 s** (the workspace's 3.08 s) | `cargo test -p core-run` **6.66 s** (93 tests) | **7,930** lines of Rust. Under both budgets (10 s, 40,000 lines).

Three numbers before that (the fan-out: need TAG-N7, audits M33 and M23; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-run`, on the builders' host, other builders on the machine): `cargo check -p core-run` after a warm one-line edit **1.51 s** (the workspace's 3.79 s) | `cargo test -p core-run` **7.87 s** (90 tests) | **7,772** lines of Rust. Under both budgets (10 s, 40,000 lines). The points are in the part "The fan-out" at the end.

Three numbers now (the Gate's seventh round; `RUNS=1 JOBS=4 tools/crate_seconds.sh`, other builders on the machine): `cargo check -p core-run` after a warm one-line edit **0.37 s** (the workspace's 2.26 s) | `cargo test -p core-run` **3.06 s** (81 tests) | **7,220** lines of Rust (7,219 before).

- G7-R1 | CONTRACT-GAP | medium | `take_over_wait` is not joined: no step of the Gate's tick takes a lapsed try over, so "the home goes first" is held by this crate's tests alone (`TRIAL[join-run-take-over-wait]`).

Three numbers now (the Gate's sixth round, the home; `RUNS=1 JOBS=4 tools/crate_seconds.sh`, other builders on the machine): `cargo check -p core-run` after a warm one-line edit **0.39 s** (the workspace's 2.25 s) | `cargo test -p core-run` **3.13 s** (build and run) | **7,219** lines of Rust. Under both budgets (10 s, 40,000 lines). This round: Run reads no home of its own. `may_claim`, `may_claim_here`, `claimable_here` and `take_over_wait` take the Gate's one answer as `Home`, and a claim of a due item reads it from `DueStart.home` (card T13); `is_home` is gone.

Three numbers (core wave, fifth run, Tue 1 Dec 2026, `tools/crate_seconds.sh core-run`, 4 jobs, on a machine shared with
other builds): `cargo check -p core-run` after a warm one-line edit 0.30 s (the workspace's check after such an edit
1.72 s); `cargo test -p core-run` 2.74 s (build and run; the two properties of the owed outcome are about 1.5 s of it);
7,182 lines of Rust (4,508 of code, 2,674 of tests; 80 tests). Under both budgets (10 s, 40,000 lines).

Seven passes: the first two are the trial's (below, unchanged); the last five are the parts "Core wave", "Core wave,
second run", "Core wave, third run", "Core wave, fourth run" and "Core wave, fifth run" at the end.

Two passes: the first (wave 2) is the parts up to "For the lead"; the second (wave 5) is the part "Second pass".

Wave 2, Sun 29 Nov 2026. Copy: `build/w2/run/core`. Read: DESIGN.md 3.15, 4.3 items 7 and 12,
part 5; step 2 parts 3.6, 3.11, 4.4, 5.1 row 16, 5.2 R7; step 3 1.14 in full, "How to read this file", 1.19 ranks 2 and 3,
part 5 choices 1 to 5, 13, 22; `crates/schedule/NOTES.md`; LIFT-MAP section 9.

## Built

- **The work's row** (`run.work`, travels; `rows.rs` `WorkRow`): the work, a copy of its kind's declaration (`WorkKind`:
  "may be taken again", and which failures are tried again), paid or not, the machines named for it, its root (a child),
  the act and Grant it started under, its proved parent, its ONE executor (`Executor { machine, fence, lease_end }`), the
  count of tries, the open try, the status of the latest try, its outcome, and the wait handed on to a next executor.
- **Table 1.14 "the executor"** as `EXECUTOR_LIFE` (states `NoExecutor`, `Held`, `Free`, read from the lease end and the
  moment handed in). Moves: naming at the first try, `renew_executor`, `give_up` (closes its try first, hands its wait on),
  `take_over` (named machine, kind that may be taken again, no outcome, lease over by this machine's wait; exact old row
  expected; fence + 1; a new try that names what it goes on from), `take_again`, `settle` (RN-12), `stood_down` and
  `stand_down` (the loser closes only its open try of that work). `may_act` / `fence_check`: the pure check of RN-13.
- **Table 1.14 "one try"** as `TRY_LIFE`, every row in the table's order, then 8 rows marked TRIAL. Moves, each giving a
  `Batch` that expects the try, its work (and a child's root) exactly as read: `enqueue` (the same work twice returns the
  run that exists), `claim` (one transaction; two claims from one view: one lands, the other is `store.stale`), `start`
  ("started" as journal entry 0, expected absent, before the work; a Grant that is gone closes the try as revoked),
  `renew` (journalled), `park`, `wake`, `give_back`, `end`, `next_try` (core or person), `lease_over` (reclaim, or
  unconfirmed), `after_restart`, `confirm` (a late receipt or a check), `write_off`, `cancel`, `stop_confirmed`, `revoke`,
  `result_lands`. Every move calls the table before it builds its batch.
- **The run's record** (seam 6, R7): `RunRecord { act, grant, parent, hold }` on each try; the renewals are the journal
  (`renewals`); what the view served is a per-try list (`record_served`, `served`); the parent of a spawned agent is a row
  keyed by the agent (`read_spawn_parent(view, agent: Id)` for Check-in); rows that end with the try (`own_row`,
  `owned_rows`), dropped in every closing batch.
- **The wait** (`wait.rs`): `WaitFor` is a row key, a kind, a due time or a person. Wait row plus an index keyed by the
  signal (length-framed, so one signal is exactly one prefix). `waking(view, feed entries, now)` gives each try to wake
  once; a person's pause never wakes from the feed. No polling, no timer.
- **Claiming what is due** (`due.rs`): `work_of_due` (one piece of work per occurrence), `may_claim_here` and
  `claimable_here` (in the vault; home machine only for a job wanted once; nothing that came with the image on a copy
  that has not joined, neither the due row nor a try of its work), `claim_due` (one batch: Schedule's `start` first, then
  Run's work, try and claim), `answer_for_schedule` and `schedule_answer_batch` (finish, fail, refuse, or wait).
- **A paid try**: claim and start refuse unless the `HoldSummary` handed in is `Held`, for this try, its work or its act,
  and the one the try already names. A next try takes a new hold.
- `kinds()` (9 kinds; the work row and the spawn row travel, the 7 others stay with a reason), `words()` (27),
  `INVARIANTS` RN-1 to RN-17 (step 3 has 17, not 14; all are listed).
- **schedule-10 settled by a rule: the Schedule says when, the Run says whether.** A failed or lapsed firing is retried
  only by the Schedule's back-off, and only when the job may be taken again; the firing after the back-off is the same
  work, and its claim is that work's next try (`TriedAgain::ByTheSchedule`; `next_try` by the core is refused for it, and a
  lapse makes no next try at once). Otherwise the occurrence is over (`Finish`) and a person asks again.

## Not built as designed

- **run-1** Step 3 1.14 has "the machine that first claims the work" name the executor. But a try is named by the fence
  number it was made under, so the fence must exist when try 1 is made (`enqueue`). Built: the executor is named at fence 1
  in the batch that makes the first try; only that machine can claim it anyway.
- **run-2** The table marks a claimed try whose lease is over unconfirmed when its kind may not be taken again. The
  journal on the same machine proves a try with no "started" entry never began (LIFT-MAP 9 asks for this distinction).
  Built: such a try is closed as lapsed, with no next try unless RN-5 allows one; it does not wait for a write-off.
- **run-3** The loser's open try is closed "as stood down" in table 1's row "settle"; table 2 has no row for it. Built:
  five rows `StandDown` (ready, claimed, running, parked, stopping to closed). An unconfirmed try is never stood down.
- **run-4** "Take again" closes the old try as lapsed, but table 2 reclaims only claimed or running tries. Built: rows
  ready and parked `Reclaim` closed, used only by `take_again`.
- **run-5** "Give up" closes the executor's try first; table 2's "give back" is the holder's, from claimed, running or
  parked. A ready try has no holder. Built: a row ready `GiveBack` closed, used by `give_up`.
- **run-6** RN-17: Run cannot close a pack's row (a pad is sealed by its pack's rule). Built: Run keeps the list
  (`run.owned`) and drops it in every closing batch; the Gate must join the pack's close of each listed row to that commit.
- **run-7** Step 3's "next try" needs the causes a kind tries again; a job's declaration (`JobDecl`) has no such list,
  only a back-off. Built: for scheduled work every failure of a job that may be taken again is tried again, by the
  Schedule.
- **run-8** An `Expectation` is a whole row's version. Every move expects the work row exactly as read, so a change of the
  row that does not touch the fence (a renewal, a cancel that arrived, another move's status) also refuses a move built
  before it; the Gate rebuilds it from a new view. Every try move also rewrites the work row (its status travels), so
  each move costs a write of a row that travels. A field expectation, or a split of the row into executor and status,
  would end both.
- **run-9** "The higher fence number, then the row's own merge" (RN-12): a kind's declaration has no merge rule, and the
  row's own merge is not defined anywhere. Built: `settle(local, arriving, now)`, the higher fence, then the later stamp,
  then the higher machine id, then the version; the count of tries and the stronger outcome are taken from both (a cancel
  is never lost). Replica must call it for `run.work`.
- **run-10** RN-9 says "if the same boot still runs it, it goes on"; the design names no boot. Built: `Holder.boot`, an id
  the Gate makes at `open` from the randomness it is handed.
- **run-11** Step 3 names two leases with one word: the executor's (on the row that travels) and the claim's (on the
  try). The design does not say how they move together. Built: a try's `renew` also moves the executor's lease end;
  `renew_executor` keeps it alive while the try is parked (RN-15); the claim's lease is `None` while parked and for a
  person.
- Built as the design says, but worth his eye: `claim_due` puts the Schedule's start marker and Run's claim in ONE commit
  (step 3 1.12 says the marker is "a transaction of its own, before the work"; the work starts later, after `call`, and
  its "started" is a commit of its own). The take-over order of machines is a value `wait_ms` handed in (a Setting the
  Gate reads); no Setting key is declared here.

## The trial points

1. **Which RN invariants need two machines.** On one Store and shown here: RN-1, RN-2, RN-3, RN-4, RN-5, RN-8, RN-9,
   RN-10, RN-14, RN-15 (first half), RN-16, RN-17 (Run's part). Shown only with two Stores whose work rows are carried by
   hand through `settle` (so they show the rule, not the exchange): RN-7, RN-12, RN-13 (a machine that learned of a
   higher fence stands down), RN-15 (second half: the lease runs out, another machine takes over). Not showable here at
   all: RN-11 (that the row reaches every machine is Replica's; here only the declaration and the fields), RN-12's
   "once two machines have exchanged" (needs Replica's exchange, with loss and delay, and the call of `settle`), RN-6's
   signature (the Gate's). The window "what is not promised" (two executors until copies meet) can be stated but not
   bounded on one Store.
2. **A lease without a shared clock.** `Executor.lease_end` is a `Moment` on the recording clock of the machine that
   wrote it; `Here.now` is the recording clock of the machine that reads it. The holder compares its own lease with its
   own clock: sound. Another machine compares the holder's lease end with its own clock before a take-over: a skew of d
   makes the take-over d early or late. No RN invariant rests on that comparison. RN-13 is judged by the holder on its
   own copy and clock; a take-over only raises the fence, and RN-12 settles by fence, not by time. So skew widens the
   window of two executors (and repeated work) by d, and moves no money twice (LN, the issuer's hold). The claim's lease
   (`TryRow.lease_end`) is set and judged on one machine: one clock. What a lease needs is a clock that does not jump back
   on its own machine (the Gate's floor, as SC-8); a clock set back makes a holder believe longer that it holds.
3. **The cutoff per attempt (B2-01).** No RN invariant needs it. Unknown never becomes a retry (RN-4); effects stop at
   the lease and the fence (RN-13); a cancel never retries (RN-14). A cutoff bounds how long a job runs and spends on the
   machine: that is the compute pack's and the line's cap. Not built; it would be one more field of the claim
   (`OPEN[B2-01]` at `claim_in_memory`).
4. **What "what it was served" costs.** One Store row per distinct row served to a try: key = try id (33 bytes) + the
   served row's table and key; body = that key, its version (33 bytes) and its place (about 140 bytes). About 200 to 300
   bytes per served row, written in the commit of the step that read it, on the executor's machine only (it never
   travels). A try that reads 10,000 rows writes 10,000 rows (2 to 3 MB). A row served again is one entry. When the
   rows may be dropped is not designed (they serve the floor of a later send and the receipt); nothing drops them yet.
   Keeping only the floor (the strictest place) would cost one row per try, and would lose #9395 (an answer naming the
   rows it was given).

## Open questions and choices marked

`OPEN[B2-02]` (lib.rs `kinds`), `OPEN[B2-01]` (tries.rs `claim_in_memory`). `CHOICE[C12]` (due.rs), `CHOICE[C31]` (tries.rs
`cancel`, `result_lands`), `CHOICE[C37]` (`check_hold`), `CHOICE[C50]` (`settle`), `CHOICE[C51]` (`lapse`), `CHOICE[C52]`
(`park`), `CHOICE[C75]` (`WorkKind`). TRIAL run-1 to run-11 as above. The design is silent on a restore over a live vault
for Run's kinds: all are `OverLive::Live` (an old try never comes back), unmarked.

## Invariants not tested here

- RN-6: the receipt is the Gate's, signed with the machine's key; here only that `end` is refused on another machine.
- RN-10: the Grant is looked up at claim and start by the Gate; here `grant_live` is handed in, and `revoke`.
- RN-11, RN-12 (the exchange), RN-13 (at the real send, the Gate's last point before the bytes): see trial point 1.
- RN-16: the landing itself is the Gate's; here `result_lands` says where.
- RN-17: the pack's close of its rows is joined by the Gate; here the list ends in the closing batch.

## Left to build

- The two declarations for step 4 sketched in 1.14 (not asked). Interrupt and Redirect (moves of the holder's machine
  that change no state). A pack's finer states over this table (compute's attempt). Retention of the journal, the served
  list and closed tries. The Setting keys for the lease length and the order of take-over (values handed in here).

## Lifted

No code copied. Three shapes taken and rewritten as values and batches: the executor's fields and "expired at"
(`crates/oneiron-records/src/agent_dispatch/run_task.rs:14-36`: `node_id`, `generation`, `held_until` became `machine`,
`fence`, `lease_end`); the take-over that expects the exact old lease and makes a try in the same write
(`crates/oneiron/src/agent_dispatch/run_handover.rs`); the fence before every send
(`crates/oneiron/src/outbound/dispatch_pipeline/transport.rs:125-182`) as the pure `may_act`. The queue's read-then-recheck
claim (`attempt_queue/engine/enqueue_claim.rs`) is replaced by the batch's expectation. Not lifted: lapse as the same try
(choice 3), the reaper's timers, the feature hooks of the old queue.

## For the lead

- Replica: call `core_run::settle` when a `run.work` row arrives and a copy is there (run-9).
- Gate, `open`: make a boot id; call `after_restart(view, here, boot)`. Hand every move `Here { machine, copy, now }`.
- Gate, `tick`, in step 2 4.4's order: `core_schedule::due` → `claimable_here` → `claim_due` (lease and hold handed in)
  → `call` → `start` (its own commit) → effects, each after `fence_check` → `end`; then `answer_for_schedule` and
  `schedule_answer_batch` for each row in `core_schedule::started`. Also at `tick`: `waking` over the feed since its
  cursor, then `wake`; `ready` then `claim`; `lease_over` for tries whose claim's lease passed; `renew_executor` for its own
  work; `stood_down` then `stand_down`; `cancel` again for cancelled work with an open try here; the markers `run.ask_stop`.
- Gate: join the pack's close of `owned_rows` to every batch that closes a try (run-6); sign the receipt of `end` (RN-6);
  look the Grant up for `start` and call `revoke` on a take-back.
- Check-in: `read_spawn_parent(view, agent: Id) -> Option<SpawnParent>`.
- Store: a field expectation (or a version of part of a row) would end run-8's needless refusals.
- Machine: tests here build a `MachinePart` with a home through its stored form; a constructor for tests would be simpler.
- Schedule: `JobDecl` could name the causes it tries again (run-7). `DueItem` does not say whether its row came with the
  image; `may_claim_here` reads the due row for it.
- No outside crate added.

## Second pass

Wave 5, Sun 29 Nov 2026. Copy: `build/w5/run-2/core`. Read again: DESIGN.md 3.15; step 2 seam 3.6
and R7 in 5.2; step 3 1.14 in full, 1.12 (for the crash cases), 1.17's rows from "bind and journal" on, 1.19 ranks 2 and 3;
`crates/gate/NOTES-G7-TICK.md`, `NOTES-G7-EFFECT.md`, `crates/gate/src/tick/due.rs`, `crates/gate/src/effect/step.rs`,
`crates/schedule/NOTES.md`. Every public name, signature and behaviour of the first pass stays; the 27 first-pass tests pass
unchanged. Inside the crate, `end`, `confirm`, `start`, `claim_due` and the paid check were split into their in-memory part
and their batch, so that the new moves share them; their batches are the same as before.

### What was added, and for whom

1. **Fewer commits per try** (gate-g7-15; gate-g7-tick trial point 4). `claim_and_start(view, here, try_id, holder,
   lease_ms, grant_live, hold) -> Batch`: the claim, its lease, the ready entry removed, the hold bound, and "started" as
   journal entry 0, in one batch. `enqueue_and_start(view, here, new, holder, lease_ms, grant_live, hold) -> (TryId,
   Batch)`: the same for new work, with the work's row and try 1; no ready entry is ever written. `claim_due_and_start(..,
   start, grant_live)`: the Schedule's start marker, Run's claim and "started" in one batch. `close_and_answer(view, here,
   at, holder, how, key, signed) -> (ScheduleAnswer, Batch)`: Run's end and the Schedule's finish, fail or refuse in one
   batch (optionally with the signed end, item 6). Invariants kept, as the doc comments and tests show: RN-1 (entry 0
   expected absent: two such batches from one view land once; a started try is never started again), RN-2 (the try and its
   ready entry expected as read and the entry removed: one claim per try), RN-3 (the fence that stands is checked, the work
   row expected as read), RN-9 ("started" names the boot), RN-10 (`grant_live` is the Gate's look-up inside the commit; gone,
   the claim is refused and nothing starts), RN-13 (`fence_check` before the effect is unchanged), LN-4 (the hold).
   **Is it a new row?** No. It compresses two sentences of the one-try table, "ready | claim | ... the holder and the lease
   end; the ready entry is removed: one transaction | claimed" and "claimed | start | ... "started" in its journal, before
   the work exists | running" (and "none | enqueue" for `enqueue_and_start`). Every check of each row is made in the
   table's order and `TRY_LIFE` is passed through both rows in memory; only the state "claimed" is never written. The table
   asks for "one transaction" for the claim and for "started" before the work; it never asks for two commits. What it
   changes is said as run-12. With these a send is two commits of Run (before and after the send) plus the act's own, and a
   firing is three (claim and start; the act; end and answer), two when the Gate joins a core job's batch into the last.
2. **A next try after an unknown outcome** (gate-g7-1, gate-g7-2, gate-g7-16). `outcome_unknown(view, here, at, holder)`:
   the live holder says its effect's outcome is unknown; the try ends as RN-9 says for its kind (lapsed with its next try
   when it may be taken again, else unconfirmed), never "failed". `next_try_after_unknown(view, here, work, basis,
   lease_ms)` with `AfterUnknown` as data: `MayBeTakenAgain` (RN-5: no person; an unconfirmed try n closed as lapsed),
   `Idempotent { act }` (the same act's id; try n closed by "a check" that could not tell, cause `run.outcome_unknown`; the
   work keeps no outcome), `PersonAnswered { ask, owner }` (try n written off by that Owner, RN-4; the next try is that
   person's ask; the settled ask's id is kept on the new try, `TryRow::again`). One batch: try n closed, the executor taken
   again under the next fence when its own lease ran out (the row "take again": "every effect the old try may have been
   making is checked first (GA-5)"), try n+1 ready. **Sent again under the same act's id is a NEW try**: RN-1 ("A try
   starts at most once") and the row "claimed | start | "started" in its journal, before the work exists": a send again is
   work again, and only a "started" of its own tells after a crash in the middle of it that the second send may have left
   (RN-9). The act stays the same: the new try's record names the act the work started under, which it "uses again and
   never swaps" (RN-10, R7). Tests: `rn_5_...`, `rn_1_an_idempotent_effect_is_sent_again_by_a_new_try_under_the_same_acts_id`,
   `rn_4_neither_needs_an_owners_answer_...`.
3. **The work of a started occurrence** (gate-g7-tick-10). `work_of_occurrence(key, occurrence) -> WorkId` (Run's rule;
   `work_of_due(item)` now calls it, same ids), `StartedOccurrence { key, started_at, occurrence, work }`,
   `started_occurrence(view, key)`, `started_work(view)` (Schedule's `started` with the work of each), and
   `answer_for_started(view, started)` (the answer by both tables, item 7). Nobody rebuilds a work id outside Run.
4. **A try's lease as a Setting** (gate-g7-tick-6, gate-g7-7). `keys() -> Vec<KeyDecl>`: `run.lease_ms` (default 15 min,
   today's executor lease of a send) and `run.take_over_wait_ms` (default 5 min, today's grace before a machine that is not
   the home takes a run over). Both `CompareRule::NotComparable`, at the vault and at a machine (the narrowest row decides),
   restore live, refusing no work. `lease_ms_of(value)`, `take_over_wait_ms_of(value)` read a value in force (refused with
   `run.not_a_duration`); `take_over_wait(machines, machine, others_wait_ms)` is the order: the home machine at the lease
   end, every other after the wait (`run_handover.rs:13-15`).
5. **A paid try** (gate-g7-tick-17). `may_claim_paid(work, tr, hold)` is the one rule (it was the private `check_hold`;
   every claim and start calls it, nothing else decides it), and `hold_for(PaidTry { try_id, work, act, named }, hold)` the
   same rule on ids, which the Gate can ask before a firing's try exists. The hold is bound to the try once, at its claim,
   and every later look finds that one. **The one field `JobDecl` would need**: `pub paid: bool`, "money may leave for a
   firing of this job": the Gate then takes the hold for the firing's act (Line's `HeldFor::Act`; a firing again after a
   back-off is a new act, so a new hold, as "takes a new hold each time" asks), quoted as the job's verb declares (D2), and
   hands `DueStart { paid: job.paid, hold }`.
6. **The end of a try, signed** (gate-g7-tick-18). See "RN-6 between two machines" below. `EndClaim { work, try_id, fence,
   machine, how }` and `signed_bytes()` (prefix `run.end\0`, then postcard), `EndVerdict { act, signer, claim }` (the Gate's,
   made only for a signature it verified), `SignedEnd { try_id, act }` on the work's row (`WorkRow::signed_end`; `settle`
   keeps it while it names the latest try), `check_signed_end(work, verdict, machines)` (pure), `end_signed` and
   `confirm_signed` (the moves with the verdict as a parameter), `arriving_end_carried(local, arriving, verdict, machines)`
   (for `receive`).
7. **The two crash cases** (gate-g7-tick trial point 4). See "The two crash cases" below. `reclaim_unstarted(view, here,
   try_id, boot)`, `take_again_unconfirmed(view, here, try_id, kind_in_force, lease_ms)`, `recover_after_restart(view,
   here, boot)`, and `answer_for_started`. One first-pass behaviour is widened: `claim_due` of an occurrence whose latest try
   never started (closed as lapsed or given back, no "started" in the journal) now makes the next try also for a job that
   may not be taken again; it refused with `run.needs_a_person`. Only `answer_for_started` leads there.
8. **What the run was served** (R7). `drop_served(view, here, try_id, need: ServedNeed { sends_unfrozen, replay_until })`:
   the try is closed or written off, no send of it still takes its floor from the list, no replay reads it; one batch that
   deletes every `run.served` row of the try. The condition is the Gate's value. See "What the design must decide" below.

New words (10): `run.work_exists`, `run.not_the_same_act`, `run.end_not_signed`, `run.still_needed`, `run.not_a_duration`,
`run.has_started`, `run.not_claimed`, `run.not_unconfirmed`, `run.another_kind`, and the cause `run.outcome_unknown`. One new
row of `TRY_LIFE`: `Unconfirmed --Reclaim--> Closed` (run-21). New private fields of stored rows: `WorkRow.signed_end`,
`TryRow.again`, `TryRow.end_act`. Tests: 15 new (42 in all), all pass.

### New TRIAL points

- **run-12** (one_commit.rs, due.rs `claim_due_and_start`, occurrence.rs `close_and_answer`). Step 3 1.14's claim and start
  are two rows; built as one commit (not a new row, above). What changes: RN-10's look-up "at the claim and at the start" is
  one look-up at one moment; step 3's "a crash between claim and start" has no window left. For a firing, step 3 1.12 says
  the start marker is "a transaction of its own, before the work"; `claim_due` (first pass) already joins it to the claim,
  and `claim_due_and_start` joins "started" too. The close of a try and the Schedule's next due time are two moves of two
  notions; nothing asks for two commits.
- **run-13** (unknown.rs `outcome_unknown`). The table marks a try unconfirmed only "the lease is over"; a holder that knows
  its outcome is unknown says so at once, by the same rows (`Running --MarkUnconfirmed--> Unconfirmed`, or the reclaim row).
- **run-14** (unknown.rs, `Idempotent`). The look-up that could not tell closes try n without a receipt, and the core makes
  try n+1 of a kind not declared "may be taken again": RN-4 ("blocks the next try until a receipt or an Owner's write-off")
  and RN-5 are bent for an effect declared idempotent, as step 3 1.17 ("A verb declared idempotent is sent again") asks.
  The design must say which of the two tables wins; built: 1.17, through 1.14's row "a check".
- **run-15** (unknown.rs, `PersonAnswered`). The Owner's answer is the write-off and the ask again, in one batch. Run keeps
  the settled ask's id and cannot check it: Check-in is above Run. The Gate judges that the ask settled with a go, by an
  Owner who holds the power.
- **run-16** (occurrence.rs). The name `work_of_due` is the first pass's, for a `DueItem`; the rule on a key and an
  occurrence is `work_of_occurrence`. A started row's occurrence is read from its `next_due`: a row armed again while
  started keeps its marker and moves `next_due` (schedule-5), and its work is then not found. Schedule's marker should keep
  the occurrence it started.
- **run-17** (settings.rs). The design names the lease and the order of take-over as Settings and gives no key, default or
  order. Built: two keys with no order, defaults lifted from today's code. One key serves both leases (run-11).
- **run-18** (paid.rs). A job cannot be declared paid; the rule is reached by a due row only through `DueStart::paid`, which
  the Gate sets false today. The work id is still accepted as a hold's `held_for` (first pass); Line never makes such a hold
  (its `HeldFor` is an act or a try), so in practice a hold carries one try, or the tries of one act.
- **run-19** (signed.rs). Run cannot check a signature (no lean on Secret or Vault) and the Gate's receipt has none. Built:
  the signed bytes fixed here; the check of the Gate's verdict.
- **run-20** (recovery.rs `reclaim_unstarted`, due.rs `fired_again`). The table reclaims a lapsed claim only for a kind
  that may be taken again and marks any other unconfirmed (1.14, and "a crash between claim and start: ... reclaim or
  unconfirmed by RN-5"); 1.12 says "the start marker is found at the next pass: fail" (SC-9, "also a start that was cut
  short"). A claim with no "started" entry did nothing, so built: every kind goes back to ready (the row "give back" does
  the same without RN-5), and RN-5 is read as asking for a person only after a try that started.
- **run-21** (lib.rs, recovery.rs `take_again_unconfirmed`, unknown.rs). RN-9 says a started try with no end is "closed as
  lapsed when its kind may be taken again"; a try that stands unconfirmed while the kind in force says so (the row's copy
  of the kind is old, CHOICE C75) is closed as lapsed by a new row `Unconfirmed --Reclaim--> Closed`, without the receipt or
  the write-off RN-4 asks for.
- **run-22** (record.rs `drop_served`). What a run was served is kept and never said until when; built: dropped on the
  Gate's word, with the condition as a value.

### RN-6 between two machines: what must be signed, by whom, and what Run checks

- **What is signed**: the end of a try, `EndClaim { work, try_id, fence, machine, how }` (`signed_bytes()`), and nothing
  else of the try: "who ran it and how it ended, not that the result is good".
- **By whom**: the machine that ran the try, with its own machine key, the one Machine's record holds for it
  (`MachineRecord.key`), in the commit that ends the try (the Gate's receipt of that commit should carry it: gate-g7-tick-18);
  for a late receipt of an unconfirmed try, the old holder's machine when it can be reached again (`confirm_signed`).
- **What travels**: the work's row says the latest try ended and names the act that carries the signature
  (`SignedEnd`). A machine that receives that row believes the end only with the verdict its own Gate made of that act:
  it verified the signature with the key its Machine part holds for the signer, and the signer is a machine of the vault.
- **What Run checks, with the verdict as a parameter**: the signer is the claim's machine (RN-6: "signed by the machine
  that ran the work"); that machine is in the vault (`MachinePart`); the claim is of this work; the row's latest try is the
  claim's try, at its fence number, on its machine, closed as ended exactly as the claim says (`check_signed_end`); and, for
  an arriving row, it names that act (`arriving_end_carried`). A row whose end this machine knows already needs nothing; a
  change that is not an end (a new executor, a cancel, a write-off) is not RN-6's.
- **Not covered by RN-6**: a take-over is not signed. A machine of the vault that writes a higher fence number becomes the
  executor by RN-12 on every copy; the design trusts every machine of the vault for that, as Machine's classes say.

### The two crash cases

**1. A crash after the claim, before the start** (commit A of today's tick landed, commit B did not).
Rows as they stand: the due row is started (marker at the claim's moment; `next_due` the occurrence); `run.work` names
this machine at fence 1 with the claim's lease end, `tries` 1, `open_try` try 1, latest {try 1, claimed}, no outcome;
`run.try` try 1 is claimed by the tick's worker of the old boot, with a claim lease, `started` false; no `run.journal`
entry, no `run.ready` entry. What `after_restart` does today: `lapse` sees no "started" and closes it as lapsed (run-2),
with no next try (scheduled work). Then `answer_for_schedule`: a job that may be taken again gets `Fail`, the back-off, and
its next firing is the same work's try 2 (the tables' answer); every other job (all four of the core's today) gets
`Finish`: the occurrence ends without having run, and a one-time row (a Check-in rung's wait) is removed. Does the table
say? Twice, and differently: 1.14 "a crash between claim and start: the lease runs out, then reclaim or unconfirmed by
RN-5" (for a kind that may not be taken again: unconfirmed, which would block the row for ever); 1.12 "started | fail; or
the start marker is found at the next pass | one failure, and a later next due time" with SC-9. Neither says `Finish`.
Built (the move the table supports, "a lapsed claim goes back to ready"): `reclaim_unstarted` and `recover_after_restart`
close it as lapsed and make the next try ready at once for work that is not scheduled, of any kind (run-20); for a due row
`answer_for_started` answers `Fail` for a try closed before it started, and the next firing makes try 2. Tests from
hand-made rows: `rn_1_a_claim_that_lapsed_before_its_start_goes_back_to_ready`,
`sc_9_a_scheduled_claim_that_lapsed_before_its_start_fires_again_as_the_same_works_next_try`.

**2. A crash after the start** (commit B landed, the act's commit or the end did not).
Rows as they stand: the due row is started; `run.work` latest {try 1, running}; `run.try` try 1 running, `started`, held by
the old boot; `run.journal` entry 0 "started" by the old boot. What `after_restart` does today: a job that may be taken
again: closed as lapsed, `Fail`, the next firing is try 2 (both tables' answer); any other job: unconfirmed, and
`answer_for_schedule` says `Wait` for ever: the due row stays started, `due` never offers it, and a repeating job never
fires again until an Owner writes the try off (then `Finish`, and it counts on). Does the table say? Yes, and it says what
is built: RN-9 "unconfirmed when it may not", RN-4 "blocks the next try until a receipt or an Owner's write-off". And 1.12,
"Where order matters": "A crash between the start marker and the result: SC-9; the job's work must be one that may be taken
again, or must itself go through GA-5." So the table expects every scheduled job to be declared "may be taken again" or to
be guarded by GA-5; the core's four jobs are neither (gate-g7-tick-19). Built (the move the table supports, "an
unconfirmed try of work that may be taken again gets its next try without a person"): `take_again_unconfirmed`, with the
kind's declaration in force handed in: closed as lapsed (RN-9's end for that kind, run-21), the row's copy of the kind
replaced, the next try at once, or for a due row `Fail` and the next firing. Tests from hand-made rows:
`rn_9_an_unconfirmed_try_of_work_declared_may_be_taken_again_gets_its_next_try_without_a_person`,
`rn_9_a_repeating_job_whose_try_stands_unconfirmed_fires_again_once_declared_may_be_taken_again`.

**What the design must decide for work that may not be taken again.** (a) Whether a claim with no "started" is unconfirmed
(1.14) or a failure the Schedule backs off from (1.12); built: back to ready (run-20). (b) Whether a repeating job's due
row waits on an unconfirmed occurrence (built, `Wait`) or counts on: the next occurrence is ANOTHER piece of work, which
RN-4 does not block (it blocks the next try of the same work); counting on would leave the unconfirmed work to its Owner
and keep the job alive. (c) Whether "a check" (the row "unconfirmed | a late receipt; or a check") may be a look-up in the
Store for a job whose whole effect is a commit inside it: that commit is found or not, so the try can be confirmed done or
not-run with `confirm`, without a person and without declaring the job "may be taken again". (d) Whether the core's own
jobs are declared "may be taken again" (1.12 says they must be, or be GA-5's); that is a line in each notion's `jobs()`.

### What the design must decide about what the run was served

(a) The floor of a send: G7-effect freezes the route and the rows served into the intent when it is bound, so the list is
not needed for a floor once the try is closed and its sends are written; if the Gate did not freeze them, it is needed
until every intent of the try's act is closed (`sends_unfrozen`). (b) Exact replays (#9395): whether a replay reads a closed
try's list, and for how long; no Setting is declared (`replay_until`). (c) Erase (seam 8): a served entry names a row's key
and version, not its bytes; whether an erase must drop the entries that name an erased row. (d) Whether the end's receipt
("what changed") names what was read. Until (b) and (c) are decided, the move exists and nothing calls it.

### The trial points asked, plainly

- **Is Run's table right for a plain send, or is a send another kind of thing?** After building both: a send is another
  kind of thing, which can ride a Run try only as a narrow profile of its table. A send uses four of the table's rows
  (enqueue, claim and start fused; end; mark unconfirmed; and the next try's three grounds), and never reaches ready,
  claimed, park, wake, give back, reclaim, take over or settle: the Gate names one machine for it, its kind is not taken
  again, and its next send is decided by GA-5 (look-up, idempotent, the owner), not by RN-5. What Run gives it is real but
  small: "started" with the boot before the bytes leave (so a crash before the send is told from one after it, which saves a
  look-up), and the fence before the bytes (RN-13). The Gate's intent already is the act's journal (GA-9: an intent with no
  outcome is unknown). Where a Run try does earn its place for a send is a send made by a run that can move: the agent's run
  on machine A asks for a send, its root is taken over by B, and A's send must stand down. That holds only if the send's
  work is a CHILD of the run's work (`NewWork.root = Some(<the run's work>)`), so that `fence_check` reads the root's fence;
  the effect builder makes every send a root named for one machine, so this is not checked today. My recommendation: keep
  the send in Run as a declared profile (two commits: `enqueue_and_start`, then the end or `outcome_unknown`), make it a
  child of the run that asked for it, and let 1.17 (GA-5) rather than RN-5 decide its next try, as `next_try_after_unknown`
  now lets it.
- **Which RN invariants remain shown only by hand-carried rows between two stores**: RN-7 (a take-over), RN-12 (settle and
  stand down), RN-13 (a machine that learned of a higher fence sends nothing), RN-15's second half (the lease runs out and
  another machine takes over), and now RN-6 between two machines (a work row carried by hand and a verdict written by hand:
  no signature is made or verified in Run's tests). Not showable here at all: RN-11 (the travel itself), RN-12's "once two
  machines have exchanged", RN-6's signature, RN-10 (the Grant's look-up is a value handed in).

### For the owners of `tick.rs` and `effect.rs`: the calls that replace their own work

`tick` (`crates/gate/src/tick/due.rs`, `waits.rs`; `open.rs`):
- `LEASE_MS` (tick-6): the value in force of `core_run::KEY_LEASE_MS` (`core_setting::value_in_force` at this machine), read
  by `core_run::lease_ms_of(&in_force.value)?`. In `tables.rs`, Run's part: `p.part.keys = core_run::keys();`.
- Commits A and B of `fire_one`: `core_run::claim_due_and_start(&view, &here, item, job, &gate.folded.machine, start,
  armer_grant_live(gate, item, now))`; on a refusal with `core_run::words::GRANT_GONE`, `core_schedule::refuse(&view,
  &item.key, now)` in its own commit (C35), in place of a try closed as revoked. The try's reference after it lands:
  `core_run::read_try(&view, claim.try_id)` then `.reference()`.
- Commit D and the answer: `core_run::close_and_answer(&view, &here, at, &holder, how, &item.key, None)` (or `Some((&verdict,
  &gate.folded.machine))` once the Gate signs ends) gives `(answer, batch)`, one commit; a held act still `core_run::park`.
- `answer_started`: `for s in core_run::started_work(&view)` then `core_run::answer_for_started(&view, &s)` and
  `core_run::schedule_answer_batch(&view, &s.key, now, answer)`; `work_of_started` and `work_of` go (tick-10).
- At `open`: `core_run::recover_after_restart(&view, &here, gate.boot)` in place of `after_restart`.
- The lapsed step: for a claimed try, `core_run::reclaim_unstarted(&view, &here, try_id, gate.boot)` first; on
  `run.has_started` or `run.not_claimed`, `core_run::lease_over` as today.
- Rows that stand unconfirmed once a job is declared "may be taken again": `core_run::take_again_unconfirmed(&view, &here,
  try_id, &core_run::WorkKind { name: job.name.clone(), may_be_taken_again: true, tried_again: core_run::TriedAgain::ByTheSchedule },
  lease_ms)`.
- A take-over's `wait_ms`: `core_run::take_over_wait(&gate.folded.machine, here.machine,
  core_run::take_over_wait_ms_of(&<value in force of core_run::KEY_TAKE_OVER_WAIT_MS>)?)`.
- A paid firing (tick-17), once `JobDecl.paid` exists: the hold for the firing's act first, `core_run::hold_for(PaidTry {
  try_id, work, act, named: None }, Some(&hold))` to ask, then `DueStart { paid: job.paid, hold: Some(&hold), .. }`.

`effect` (`crates/gate/src/effect/step.rs`):
- `SEND_LEASE_MS` (g7-7): as `LEASE_MS` above.
- The first move of `written` and `start_and_send`'s start (g7-15): `core_run::enqueue_and_start(&view, &here,
  new_work(gate, &row), sender(gate), lease_ms, true, hold.as_ref())`, joined with `put_intent` in one commit; the commit
  door's look-up of the Grants stays the GA-2 check (a refused commit wrote nothing, and `power_ended` refuses the intent).
- A ready next try: `core_run::claim_and_start(&view, &here, open, sender(gate), lease_ms, true, hold.as_ref())` in place of
  `claim` then `start`.
- The port said "unknown" while the try runs (g7-16): `core_run::outcome_unknown(&view, &here, tr.reference(), &holder)` in
  place of `close_try(.., EndHow::Failed { cause: SEND_OUTCOME_UNKNOWN })`: the try is unconfirmed, not failed.
- The look-up cannot tell and the verb is idempotent (g7-2): `core_run::next_try_after_unknown(&view, &here, row.work,
  core_run::AfterUnknown::Idempotent { act: row.key.call.0 }, lease_ms)`, in place of the close as failed, the later
  `take_again` and `next_try(Asker::Person(actor))` (g7-1 for this case).
- The Owner's "send again" (`settle_unknown`): `core_run::next_try_after_unknown(&view, &here, row.work,
  core_run::AfterUnknown::PersonAnswered { ask: <the settled ask's id>, owner }, lease_ms)`, joined with Check-in's `spend`
  in one commit, in place of `write_off`, the later `take_again` and `next_try(Asker::Person(again_by))`.
- A try of an earlier boot found claimed: `core_run::reclaim_unstarted(&view, &here, open, gate.boot)`: nothing was sent,
  so the send may go at once, with no look-up; found running: `after_restart`'s lapse as today (unconfirmed, then GA-5).
- Still a bend after this pass: the look-up's "not there" closes the try (`confirm`) and the next try is a person's ask in
  Run (g7-1). By run-20's reading (a try that did nothing asks for no person) the design could let the core make it; not
  one of the three grounds asked for, not built.
- A send of an agent's run: `NewWork.root = Some(<the run's work>)`, so it stands down with its root (above).

`receive` (`crates/gate/src/receive.rs`), before `core_run::settle` of a `run.work` row: `core_run::arriving_end_carried(
local.as_ref(), &arriving, verdict.as_ref(), &cx.folded.machine)?`, the verdict made from the act `arriving.signed_end()`
names.

### For the lead (second pass)

- Join Run's keys into the core's table (`core_run::keys()`, two keys); `core_run::words()` has grown by 10.
- Schedule: keep the occurrence on the start marker (run-16); `JobDecl.paid: bool` (run-18). The core's four jobs: declare
  them "may be taken again" (1.12 says so), or decide design point (c) of the crash cases.
- Gate: a signature on the receipt of a try's end over `EndClaim::signed_bytes()` (gate-g7-tick-18); `arriving_end_carried`
  in `receive`.
- The stored form of `run.work` and `run.try` gained fields; a store written by the first pass does not read in this build
  (no such store exists in the trial).
- `answer_for_schedule` is unchanged (it still says `Finish` for a claim of a job that may not be taken again, cut short);
  `answer_for_started` is the tables' answer. `ScheduleAnswer` has no new variant.
- No outside crate added.

### Marks and lifted pieces (second pass)

Marks: TRIAL run-12 to run-22 as above (`rg 'TRIAL\[run-'`); `CHOICE[C37]` moved with the paid rule to `paid.rs`; no new
OPEN or CHOICE mark. Lifted, as values and one rule, no code: the default lease, `SEND_EXECUTOR_LEASE_HOLD_SECS = 15 * 60`
(`crates/oneiron/src/outbound/connector_task.rs:154`); the default wait, `AGENT_RUN_HANDOVER_GRACE_SECS = 5 * 60`
(`crates/oneiron/src/agent_dispatch/run_placement.rs:150`); the order "at expiry when it is the vault's elected home node,
else a grace later" (`crates/oneiron/src/agent_dispatch/run_handover.rs:13-15`) as `take_over_wait`.

### Invariants not tested here (second pass)

- RN-6's signature: made and verified by the Gate; here only the verdict is checked.
- RN-10 at `claim_and_start`: `grant_live` is a value; the look-up inside the commit is the commit door's (GA-2).
- The two crash cases across a real crash of the Gate: the rows are hand-made as the crash leaves them.

## Size

Both passes: code 3,665 lines (`src/*.rs` without `tests.rs`; the second pass added 853 in seven new files and about 220 in
the old ones), tests 1,230 lines (`src/tests.rs` and `src/tests/second_pass.rs`), 42 tests, all pass. Last runs, warm, after a
touch of `lib.rs`: `nice -n 10 cargo check -p core-run` 6.1 s, `nice -n 10 cargo test -p core-run` 5.6 s (the first pass:
0.42 s and 1.03 s on a quieter machine).

## Core wave (third pass, Tue 1 Dec 2026)

One run of 50 minutes. Started from the crate as wave 0 left it (4,896 lines, 42 tests). Of
the old engine, `crates/oneiron-server/src/gpu_execution_node/jobs/journal.rs` and `journal_file.rs` (1,159 lines) and
parts of `crates/oneiron/src/run_tree/ask_wait.rs` and `signal.rs` were read for their rules; no file was brought.

### Built

- **Read coverage** (`read_coverage.rs`, kind `run.read_coverage`, the tenth kind; it travels). One row per try and source,
  written once in the commit that closes the try: the source, its version, the unit, what the try was asked to read (the
  pack's word) and what the core's view served it (summed from `run.served`). `close_read(view, try, asked, closing)` joins
  the rows to any batch that leaves the try closed and refuses any other batch (`run.not_a_close`). Nothing asked: no row.
  The unread parts, why a reader stopped and the children are worked out by a lens and not stored.
  `read_coverage_of(view, source)` is the one scan by source.
- **A part of a served row** (`record.rs`): `Served.part` (`None`: the whole row). A part is an entry of its own in
  `run.served`, so the parts of one row add up. `run.served` is now written in the stored form (`Draft::in_form`).
- **A Grant taken back ends a reserved job** (`tries.rs`): `grant_rechecked(view, here, try, grant_stands)` is the judgement
  on values; the table has the row claimed, stop, closed beside the rows for a running and a parked try.
- **A woken try across a reopen** (`tries.rs`): `wake_held_by` hands the woken try to the worker of the process that wakes
  it. The try, its number, its record and its journal stay: it resumes as the same act.
- **A job declared paid** (`due.rs`): the work of a due job is paid when its declaration says so (card T17).
- **The line of tries** (`record.rs`): `line_of_tries`, the tries a try goes on from, as a view over the try rows, in a loop.
- **A change before the park wakes nothing** (`wait.rs`): `waking` leaves out a change that landed before the commit that
  wrote the wait, by the feed entries' commit numbers. The Gate held this rule with a stand-in of its own (gate-j2-15).
- **The old job journal's rules** (no code brought): a start recorded before its effect and a record's number that only
  goes up are `run.journal`'s keys (entry 0 expected absent, each later entry written once); an ended key that takes no
  further end is the table's closed try; a journal of another history is the try's `made_on`. Its file discipline (framed
  records, synced before the reply, a torn tail cut off, one writer) is the Store's log's, not Run's: Run's journal is
  rows of the Store's one commit.

### Points

run-23 | TABLE-GAP | medium | Read coverage counts bytes of one row only. "Items of a set in key order" needs the view to witness an item's number in the set as it was listed; a served entry does not carry it.
run-24 | CROSS-NOTION | heavy | `wake` keeps the worker that parked the try; the Gate asks `after_restart` at every tick, so a try woken after a reopen was taken for an earlier boot's. `wake_held_by` mends it on Run's side; the Gate's two calls of `wake` still have to move (`TRIAL[join-run-24]`).
run-18 | TYPE-GAP | light | Resolved in the core wave: a job's declaration can say that money may leave for it, and the claim of a due row reads it there; the mark in `paid.rs` is gone.
run-25 | CROSS-NOTION | medium | Resolved in the mail wave: `DueStart.paid` is gone and the claim reads the job's declaration alone (`JobDecl.paid`); the Gate's tick takes the hold of a job declared paid before the claim (`TRIAL[join-run-25]` is out).
run-p3-1 | CROSS-NOTION | medium | The repeat of a landed act (`paid.rs`, `landed`): work the Schedule tries again is claimed with the SPENT hold of its try's own act, because an occurrence has one act and an act's commit spends its hold, so the try can only repeat the landed act and close. Every other paid work is still claimed and started only with a hold that is held; whether the same holds for a try of other work under an act that landed is the lead's to say.
run-26 | CONTRACT-GAP | heavy | Nothing outside this crate calls `record_served`, so through the Gate no try has a record of what it was served and every read coverage row would say "nothing read". A lens must read an empty `read` as "not known" until the Gate hands its view's served rows over.
run-27 | CONTRACT-GAP | medium | `asked` is a value handed at the close. For a close nobody is there for (a lapse, a cancel, a take-back at tick) the Gate has to hold it meanwhile; Run keeps no list of what a try was asked to read.
run-28 | TYPE-GAP | medium | A result row is joined to its work, not to its try: its stamp names its receipt, the receipt names the call, and the call is the act every try of the work carries. No index goes from an act to its work. The try's id on the receipt would make the join exact.
run-29 | SILENT | medium | Resolved in the second run (the index of open tries): `after_restart` and `recover_after_restart` scanned and decoded every try of the table at each call.
run-30 | TYPE-GAP | light | Resolved in the second run (every row is in the stored form; no positional read is left). Before: every row of Run but `run.served` and `run.read_coverage` was a positional body (`Draft::of`): a field added to one of them changes what old bytes read as. `close_read` decodes the try's draft positionally to see that the batch closes it (one new place; `signed.rs` has the other).
run-31 | TABLE-GAP | light | A ready try has no row for a Grant taken back: nothing reserved it, and its Grant is looked up at the claim, by the Gate.
run-33 | CROSS-NOTION | light | The Gate still drops a wake whose change came before the park by a check of its own (its mark gate-j2-15); `waking` holds the rule now, so that check can go.
run-32 | TABLE-GAP | medium | See run-39 to run-41 of the second run for where each lives. No code here holds three properties of the old fixes: a deadline lent to a child (no cutoff per attempt), active slots with fair sharing (`ready` lists in key order), a boundary pause with a grace window.

### Where a stopwatch or a counter will hang

- `close_read`: rows written per close, bytes per row, seconds added to the closing commit.
- `record_served`: entries written per step of a try.
- `waking`: feed entries read, look-ups in the wait index, tries woken per tick.
- `claim`, `start`, `end`: seconds a try waited ready, seconds from "started" in the journal to its end (a step's real duration; both moments are already handed in).
- `after_restart`, `recover_after_restart`: tries scanned per call.
- `line_of_tries`: tries walked per call.

### Tests added (each proves a promise or a door)

- `the_commit_that_closes_a_try_writes_once_what_it_was_asked_to_read_and_what_its_view_served`: the row, its key, its kind, that it travels and outlives the served entries.
- `a_part_whose_served_entry_is_gone_is_not_read_and_a_try_that_lapsed_still_says_what_it_was_served`: `read` is a witness, not a claim; a try that did not end still writes its row.
- `read_coverage_is_joined_only_to_a_batch_that_leaves_its_try_closed_and_nothing_asked_writes_no_row`: the door.
- `a_served_entry_written_before_the_part_existed_still_reads_and_a_whole_row_is_written_as_before`: old bytes still read.
- `merged_ranges_hold_each_served_unit_exactly_once` (a property): no unit is counted twice or lost.
- `rn_10_a_grant_taken_back_ends_a_claimed_try_and_a_running_try_and_a_grant_that_stands_changes_nothing`: the ruling.
- `rn_9_a_parked_try_woken_after_a_reopen_goes_on_as_the_same_try_and_is_not_taken_for_an_earlier_boots`: one answer, once, across a reopen.
- `rn_7_the_line_of_tries_is_walked_once_each_in_the_order_of_its_links_however_long_it_is`: 401 tries, no depth cap.
- `a_job_declared_paid_fires_only_with_a_hold_that_is_held_for_its_firing_and_nobody_says_paid_by_hand`: card T17.
- `a_stop_asked_of_a_running_try_leaves_its_lease_end_as_it_was_also_when_it_is_asked_again`: an old fix.
- `a_missing_try_and_a_try_that_does_not_read_are_told_apart_and_neither_is_run`: an old fix.
- `a_journal_entry_is_written_once_of_two_renewals_built_from_one_view_only_one_lands`: the old journal's rising number.
- `rn_8_a_change_that_landed_before_the_park_does_not_wake_the_try_and_one_after_it_does`: a wait wakes on its release only.

## Core wave, second run (fourth pass, Tue 1 Dec 2026)

One run of 50 minutes, on the answers to the third pass's lines. Started from the crate as the
third pass was merged (5,418 lines, 55 tests). Of the old engine, `crates/oneiron/src/run_tree/mod.rs`, `render.rs` and
`adapter.rs` were read for the rules of the run tree; no file was brought.

### Built

- **Every row of the Run in the stored form** (`rows.rs`): `run.work`, `run.try`, `run.journal`, `run.ready`, `run.wait`,
  `run.wait_index`, `run.spawn`, `run.owned` join `run.served` and `run.read_coverage`: one version byte, then the fields by
  name. ONE writer (`in_form`) and ONE reader (`read_row`) for all twelve kinds; `work_body` gives a work row's bytes to
  the Gate's `receive`. The signed bytes of an end (`signed.rs`) are in the same form. The crate no longer names a
  positional format, and the dependency on it is gone.
- **The index of open tries** (`run.open_try`, stays on its machine; key: the try): written with each new try, removed in
  `release`, which every close passes. `open_tries(view)` reads the index and then each open try by its key.
  `after_restart`, `recover_after_restart` and `stood_down` keep their signatures and read the open tries only.
- **The claim takes whether the Grant stands** (`tries.rs`): `claim_under_grant(.., grant_stands, hold)` refuses
  `run.grant_gone` and leaves the try ready. The rule is in `claim_in_memory`, the one place every claim passes;
  `claim_and_start`, `enqueue_and_start` and `claim_due_and_start` lost their own copies of the check.
- **How long a try took and waited** (`closing.rs`): `close_timed(try, took, waited, closing)` joins two measured
  lengths (`core_rows::time::Measured`: a length, or "not measured" with one of six reasons) to the batch that closes a
  try. The Gate measures and hands them in; Run subtracts no two moments. They are kept on the try's row.
- **The run tree** (`tree.rs`, kind `run.child`; it travels with the child's row): the index from a root to the work its
  tries started, and two paged views over it, `children_of` and `run_tree`, each read from one view of the vault.
- **A park the feed's page does not reach** (`wait.rs`): a wait keeps the number of the commit its park was judged on;
  `waking` wakes it only on a change after that commit, and after the wait's own commit where the entries hold it.
- **A served entry is keyed by its version too** (`record.rs`), so two versions of one row are two witnesses.
- **The last change decides** (`closing.rs`, `closed_by`): read coverage and the measured lengths are joined only to a
  batch whose LAST change to the try's row is a put of a closed try.
- **A due row is read through the Schedule's reader** (`DueRow::from_row`); the place of a due item is only where the
  Run's rows are kept.

### Points

run-34 | CROSS-NOTION | heavy | Two places of the Gate handle a row of the Run without its reader or its writer: the tick reads `run.try` with a positional read (`core-gate/src/tick/waits.rs`, `tries_here`), and `receive` encodes the settled work row itself (`core-gate/src/receive.rs`, `settle_work`). With the rows in the stored form both go through `open_tries` and `work_body`; until they do, three tests of the Gate fail.
run-35 | CROSS-NOTION | medium | `claim` hands no value for the Grant and says "it stands": it is the tests' shim (third run). A path that runs work calls `claim_under_grant` with the Gate's look-up. `claim_due`, the claim of a due row without its start, takes no value either: nothing outside this crate's tests calls it.
run-36 | CONTRACT-GAP | medium | `close_timed` has no caller: the Gate measures nothing yet and writes no measurement row. `took` and `waited` of a try read `None` until it does.
run-37 | TYPE-GAP | light | Mended in the third run: a row of the Run with no canonical bytes is refused with `run.no_stored_form` and its move writes nothing. Run's rows are ids, numbers, names and lists of them, with no map, so the case does not arise today. One place still stops the process: `work_body`, which answers bytes and no `Result` (run-48).
run-38 | TABLE-GAP | medium | The run tree has two levels: a child's root is always a root (`first_try` refuses a child of a child). The old tree walked chains of parents. If a child may start work of its own, `run.child` is keyed by the parent and the views walk in a loop.
run-39 | TABLE-GAP | medium | Old fix RN22 (active slots, fair sharing between callers) is not built in the core. It is a ration: a brake that is off by default, and a pack's policy over `ready` when somebody switches it on.
run-40 | TABLE-GAP | medium | Old fix RN21 (a deadline lent to a child keeps one live cutoff) is open in the design: `OPEN[B2-01]`, chapter 2, "A small core, and packs": the cutoff per attempt is kept by the compute pack, as a default.
run-41 | TABLE-GAP | medium | Old fix RN26 (a pause at a boundary starts no new unit and lets a running one land within a grace window) is open in the design: `OPEN[B18]`, chapter 8, "What the tables still owe, by your later words": the states "interrupted" and "steered" are designed and not built.
run-42 | CONTRACT-GAP | medium | Chapter 8, "A run survives a cut": a call that cannot be repeated is not run again by itself by default, and a Setting can let it (`C29`). Run declares no such key: `next_try` and `take_again` refuse an unconfirmed try and name no Setting that would let it through.
run-43 | SILENT | light | Changed in the third run: a wait wakes only on a change that landed after its own commit, the one that parked the try, whether the page of the feed holds that commit, ends before it or begins after it. A change that landed between the view the park was judged on and the park's commit does not wake it (before the third run it did, but only when the page ended before the park). A caller that parks a try on a row reads that row in the view it parks on.
run-44 | CROSS-NOTION | light | The Gate drops a wake whose change came before the park by a check of its own (its mark gate-j2-15). `waking` holds the rule wherever the page ends (third run), so that check can go.
run-45 | TYPE-GAP | light | A measured length is whole microseconds (`CHOICE[measured-unit]` in `core-rows`): a step of the core takes less than a millisecond, the unit of a moment.

### The stand-in marks

Of the 28 marks of the trial that stood, 15 are resolved: 14 are positions on a card and are marked as the choice they
are (`CHOICE[T7]`, the rows and moves the tables lack: run-2, run-3, run-4, run-5, run-13, run-20, run-21;
`CHOICE[T19]`, fewer commits per act: run-12), and one was a note on a name (run-16). 13 stay, each with its one line
at the mark: run-1, run-6, run-7, run-8, run-9, run-10, run-11, run-14, run-15, run-16, run-17, run-19, run-22. Four more
are of the core wave: run-23 (the set unit), and three joins that wait for a call of the Gate to move (join-run-24,
join-run-25, join-run-26).

### Where a stopwatch or a counter will hang (added in this run)

- `open_tries`: tries read per call, against the tries the vault holds.
- `run_tree`, `children_of`: children per page, work rows read per page.
- `close_timed`: the place where "took" and "waited" of a try arrive; a lens sums them per kind of work.
- `in_form`, `read_row`: bytes per row of each kind, seconds to write and to read one.

### Tests added (each proves a promise or a door)

- `every_row_of_the_run_is_written_in_the_stored_form_and_read_by_its_one_reader`: eleven tables, each row in the form, each read by its reader.
- `rn_12_a_restart_reads_the_open_tries_only_however_many_closed_tries_the_vault_holds`: with a view that counts, no closed try is read and the table of tries is never scanned.
- `rn_10_a_claim_under_a_grant_that_does_not_stand_is_refused_and_the_try_stays_ready`: the Grant at the claim.
- `rn_8_a_park_the_page_of_the_feed_does_not_reach_is_not_woken_by_a_change_from_before_it`: the page's edge.
- `rn_12_the_pages_of_a_run_tree_hold_every_child_of_the_root_once_in_order_and_no_other_roots`: the paged view.
- `how_long_a_try_took_and_waited_is_handed_in_at_its_close_and_kept_as_handed`: lengths are handed in, not worked out.
- `the_same_part_served_at_two_versions_is_two_witnesses_and_each_version_keeps_what_was_read_of_it`: the served key.
- `read_coverage_is_refused_for_a_batch_whose_last_change_to_the_try_does_not_leave_it_closed`: the door at the close.
- `a_journal_entry_is_written_once_of_two_renewals_built_from_one_view_only_one_lands` (changed, same name): it now also takes the next entry's key alone, so the journal's own guard is what refuses.

## Core wave, third run (Tue 1 Dec 2026)

Five items of the lead's brief, in its order.

### Built

- **The index of the tries that ended done with a hold** (`run.done_with_a_hold`, stays on its machine; key: the try).
  Written in the commit of the end, by the two moves that end a try done (`end` and its signed and scheduled forms, and
  the late receipt `confirm`), only when the try carries a hold. `tries_with_a_hold` reads the index and then each try
  by its key: it no longer scans `run.try`. `hold_settled(view, try)` gives the batch that removes the entry; it is
  joined to the commit that settles the hold, and made twice it changes nothing.
- **A park and the end of the feed's page** (`wait.rs`, `waking`): each change is compared with the wait's own commit.
  The page holds that commit: the changes after it wake. The page does not hold it: the park's view says whether the
  commit landed before the page (every change wakes) or lies beyond it (none does).
- **The rows are read by the seam's reader** (`Row::read_in_form`): the wrapper `read_row` is gone, and a refusal for a
  row that does not read says why. **The claim of a due row is judged on values** (`due.rs`): `came_with_image` makes the
  two reads, `may_claim` judges; `may_claim_here` is the two together, with its signature as it was.
- **A row with no stored form is refused** (`rows.rs`, `in_form`): the one writer answers a `Result`; every draft and
  every helper that builds one hands the refusal `run.no_stored_form` to its move, and each move answered a `Result`
  already. No public signature changed.
- **The old `wake` is gone**: nothing outside this crate's tests called it. The tests wake with `wake_held_by`.
  `claim` is the tests' shim and says so.

### Points

run-46 | TYPE-GAP | light | A row does not say the number of the commit that wrote it (the stamp holds who, when, the act and the machine). `waking` finds a wait's own commit in the page, or reads from the park's view on which side of the page it lies. One case is read wrongly: a park judged on a view older than a whole capped page whose commit landed beyond that page is taken for a park before the page, and a change from before its commit wakes it. A commit number on the stamp, or a read of it from the view, makes the rule exact.
run-47 | CROSS-NOTION | medium | Nothing calls `hold_settled` yet: the Gate's late settlement lands Line's batch alone. Until it joins the two, an entry stays in the index after its hold is settled; the Gate's own filter (Line's row says "held") keeps the answer right, and the index grows with the paid tries that ended done, not with every try.
run-48 | TYPE-GAP | light | Two places answer bytes and no `Result`, and still stop the process if a value had no canonical bytes: `work_body` (a work's row, for the Gate's `receive`) and `EndClaim::signed_bytes` (the bytes a machine signs for an end). Both hold ids, numbers and names only. Each changes with its caller.
run-49 | CROSS-NOTION | medium | One call of the Gate that runs work still uses `claim`, the tests' shim (`core-gate/src/effect/step.rs`, the claim of an open try before a send): it hands no value for the Grant. It becomes `claim_under_grant` with the Gate's look-up.

### The stand-in marks

Three joins are resolved in this run: `join-settle-scan` (the index), `join-run-24` (the old `wake`) and `join-run-26`
(the mark at `claim`; the Gate's one call is run-49). One is added: run-46. The 13 marks of the trial that stood after
the second run stay, each with its one line at the mark; none of them is a line of code to change, each names a gap of
the design or of another crate: run-1 (the executor is named at the first try), run-6 (Run cannot close a pack's row),
run-7 (a job declares no list of causes), run-8 (an expectation is a whole row's version), run-9 (no merge rule on a
kind), run-10 (the boot id), run-11 (one renewal moves two leases), run-14 (an idempotent effect bends RN-4 and RN-5),
run-15 (the Owner's answer is the write-off and the ask), run-16 (a row armed again while started), run-17 (the
Settings' keys and defaults), run-19 (Run cannot check a signature), run-22 (until when what was served is kept). Of
the core wave: run-23 (the set unit) and join-run-25 (the Gate's tick fills "paid") stay.

### Where a stopwatch or a counter will hang (added in this run)

- `tries_with_a_hold`: entries of the index read per tick, against the tries the vault holds.
- `waking`: waits looked up per entry of the page, and wakes left to a later page.

### Tests added (each proves a promise or a door)

- `rn_12_the_late_settlement_of_a_hold_reads_only_the_tries_that_ended_done_with_a_hold_and_a_settled_hold_leaves_the_index`: with a view that counts, the table of tries is never scanned and only the two tries that ended done with a hold are read; a settled hold leaves the index once.
- `rn_8_a_park_is_woken_only_by_a_change_after_its_own_commit_wherever_the_page_of_the_feed_ends`: five cuts of one feed, and a second park beyond the page.
- `a_row_with_no_stored_form_is_refused_by_its_word_and_the_process_goes_on`: the door of the one writer.

## Core wave, fourth run (Tue 1 Dec 2026)

Five items; every public signature the Gate uses is unchanged, the new moves stand beside.

### Built

- **The wake by a row's commit number** (`wait.rs`). `waking_by_commit(view: &dyn WholeView, entries, now)` reads the
  commit that last put the wait row (`WholeView::written_at`): an unused wait was written once, by its park, so a change
  wakes it exactly when its commit number is higher. `waking(view: &dyn View, ...)` keeps its signature and its reading
  (the wait's commit found in the page, or guessed from the view the park was judged on) for a caller with a narrowed
  view; both share one walk (`woken`). The mark `TRIAL[run-46]` is gone. The Gate's tick holds the Store's snapshot, which
  is a whole view: it is the caller that hands it (one word changes in its call).
- **The outcome owed to a pack is work** (`owed.rs`; card T12; chapter 8, "An effect outside the vault", step "Tell the
  pack"). `owe_outcome` makes, for the commit that records the outcome, a work's row named by the request's key
  (`owed_work`), its first try and one entry of the new kind `run.outcome_owed` (keyed by the request's key; it travels with
  the work's row, so the next executor reads what it owes). `outcomes_owed` is the one scan the tick reads.
  `outcome_delivered` is the end joined to the entry's own commit (the try ends done under its fence; the entry leaves the
  index). `outcome_no_longer_owed` is the end for a pack that was removed and for a holder who let it go (the work is
  cancelled, a running delivery is asked to stop, the entry leaves the index). The owed work is of the kind
  `run.tell_the_pack`, which may be taken again: the delivery writes only into this vault, so a try that did not land
  delivered nothing. `outcome_delivered` passes the fence check of an effect outside first (`fence_check`, RN-13): the
  executor's lease and the claim's lease are live by this machine's clock. `end` alone does not ask that, and without it
  an executor whose lease ran out, and that has not yet seen the machine that took the work over, would deliver a second
  time. The machine that records the outcome is always named for the delivery, so `owe_outcome` refuses no new outcome
  (the record of an outcome never waits for a pack).
- **A settlement's one call** (`tries.rs`, `settled_in(view, hold, batch)`): the batch that settles a hold comes back
  with every try that carries the hold out of the index `run.done_with_a_hold`: an entry in the view is deleted, and the
  entry that this same batch would write (the close and the settlement in one commit) is taken out of the batch.
  `hold_settled(view, try)` stays.
- **A refusal never carries stored content** (`rows.rs` `unreadable` and `in_form`, used by `executor.rs` `settle` and
  `wait.rs` `load_wait`): it says which kind of row and which way it did not read (no bytes, another version, not this
  kind of row, not canonical, no canonical bytes), never the decoder's or the encoder's own text.

### Points

run-47 | CONTRACT-GAP | medium | The owed work's row does not say which of two reasons ended it without a delivery (the pack removed, or a holder let it go): both are a cancel of the work, and the Gate's receipt says which. A field for it would be a new item of `WorkRow`.
run-48 | CROSS-NOTION | medium | `run.outcome_owed` travels so that a next executor finds the request's key; its delete travels too. Nothing in this crate proves that Replica carries the entry with the work's row: the test carries it by hand.
run-49 | CONTRACT-GAP | medium | Answered in the fifth run: a let-go on a machine that is not the home is a request (`LetGo::Asked`): it cancels that copy of the work's row, which travels, and keeps the index entry; the home settles it (`let_go_asked`, then `let_outcome_go`), and a delivery that landed on the home first stands on every copy.
run-50 | CONTRACT-GAP | light | A stopping delivery (let go while it ran) is closed by `stop_confirmed`, as for any cancelled work; until then its try reads "stopping" and cannot end done.
run-51 | SILENT | light | `waking_by_commit` falls back to the page's reading for a wait whose row has no commit number (a view that keeps none); a Store that lost the number for one row would be read the old way for that row, silently.
run-52 | CONTRACT-GAP | light | `settled_in` reads every entry of the index and the try of each to find the tries of one hold; the index holds only tries that ended done with a hold not yet settled.
run-54 | CONTRACT-GAP | heavy | Answered in the fifth run: owed work wanted once is taken, taken again, taken over and delivered by the home machine in force and by no other (cards T13, T26), so the old executor that takes its own work again on a stale row is refused and the next fence number is made once. What is left across two Stores that have not met is in "Core wave, fifth run", "What two Stores that have not met still allow".
run-55 | CONTRACT-GAP | light | Not taken from card T12's wording: `unknown.rs` still says "idempotent" where the card now says "an operation of a port declared safe to repeat"; the flag is handed in by the Gate, so the name changes with the Gate's call.
run-53 | FAULT | light | Not taken from the second reader: the two findings about a store written before the index and before the new kind existed (no vault holds such rows), and the two about the fixture of the third run's tests beyond sharing `paid_running`.

### Meter places added

- `waking_by_commit`: waits looked up per entry of the page; waits answered by the fall-back.
- `outcomes_owed`: entries of the index per tick; `owe_outcome` to `outcome_delivered`: the time an outcome stays owed, and the tries one delivery took; deliveries refused at the fence check.
- `settled_in`: index entries read per settlement.

### Tests added (each proves a promise or a door)

- `rn_8_a_park_judged_on_a_view_older_than_the_page_is_woken_only_by_a_change_after_its_own_commit`: the door of the old mark run-46, with the commit number the Store gives.
- `rn_8_over_the_stores_own_pages_a_park_is_woken_by_the_page_that_holds_its_release_and_by_no_earlier_one`: the same over the Store's feed read in capped pages; it also shows that the reading without commit numbers wakes too early there.
- `a_settlement_takes_every_try_that_carries_its_hold_out_of_the_index_also_the_try_its_own_batch_closes`: a settled hold is not read again at a tick.
- `one_outcome_is_delivered_once_across_a_restart_and_a_change_of_executor`: card T12's property on one path, with the stale delivery, the stood-down executor and the second end.
- `an_executor_whose_lease_ran_out_delivers_nothing_also_before_it_has_seen_the_take_over`: the lease door of a delivery.
- `an_owed_outcome_ends_when_the_pack_is_removed_or_a_holder_lets_it_go_and_no_delivery_lands_after`: the two other ends.
- `one_outcome_is_delivered_at_most_once_whatever_the_order_of_restarts_take_overs_and_deliveries` (`tests/owed_property.rs`, proptest): the same property over random orders of eight moves of two machines, and that an outcome still owed is delivered once in the end.
- `a_refusal_for_a_row_that_does_not_read_names_the_kind_of_row_and_nothing_of_its_content`: three readers and the one writer.

Each rule was broken once on purpose (eight changes, one at a time: no fence check before a delivery; the commit read
from the page; the pending put kept; no delete of an earlier entry; the decoder's text in a refusal; no index entry for
owed work; a let-go that cancels nothing; a delivery that leaves its entry) and each time a test above failed. The
property test alone did not find the missing fence check (the path needs eight moves in one order), so that door has a
test of its own.

### Marks

`TRIAL` marks of the crate: 16 at the start, 15 now. Resolved: `run-46`. Kept, each with its one line at the mark. Checked
again in this run against the seams, the Gate and the design text, and still gaps: run-6 (nothing in the Gate reads
`owned_rows`), run-7 (`JobDecl` has no list of causes), run-8 (`Expected` is absent, present or a whole row's version),
run-9 (`KindDecl` has no merge rule), run-10 (the design names no boot id), run-16 (the due row keeps `started_at`),
run-17 (the design gives the lease no key and no default), run-19 (the Gate's mark gate-g7-tick-18 stands), join-run-25
(resolved in the mail wave: the tick takes a paid job's hold and `DueStart.paid` is gone), run-22 (choice C70 says what the record
holds, not until when). Kept on the earlier runs' reading: run-1, run-11 and run-23 (a search of the design text for
their subjects found no new sentence; step 3's tables were not read again), run-14 and run-15 (not checked again).

### The old-fix properties of brief 17, one table

id | held by | note
RN1 | `rn_2_of_two_claims_built_from_one_view_exactly_one_lands`, `rn_1_rn_2_claim_and_start_is_one_batch_...` |
RN2 | `rn_3_a_move_that_names_another_fence_or_a_stood_down_fence_changes_nothing` |
RN3 | `rn_4_an_unconfirmed_try_blocks_the_next_try_until_an_owners_write_off`, `rn_4_a_late_receipt_closes_an_unconfirmed_try` |
RN4 | `rn_5_only_a_kind_declared_may_be_taken_again_gets_a_next_try_without_a_person` |
RN5 | `rn_8_a_park_judged_on_a_view_older_than_the_page_is_woken_only_by_a_change_after_its_own_commit`, `rn_8_over_the_stores_own_pages_...`, `rn_8_a_park_is_woken_only_by_a_change_after_its_own_commit_...`, `rn_8_a_parked_try_wakes_only_on_its_signal_and_once` | exact once the tick calls `waking_by_commit`
RN6 | `rn_1_a_try_starts_at_most_once_and_a_closed_try_stays_closed`, `rn_9_a_try_found_started_after_a_restart_is_not_started_again` |
RN7 | `rn_10_a_start_whose_grant_is_gone_...`, `rn_10_a_grant_taken_back_...`, `rn_10_a_claim_under_a_grant_that_does_not_stand_...` |
RN8 | `a_stop_asked_of_a_running_try_leaves_its_lease_end_as_it_was_...` |
RN9 | `rn_15_a_parked_try_is_not_reclaimed_on_its_own_machine_...` |
RN10 | `rn_17_the_rows_a_run_owns_are_closed_in_the_commit_that_ends_it` | Run's own list; the pack's rows are the Gate's join
RN11 | `work_of_occurrence_is_the_rule_of_work_of_due_and_started_work_names_it` |
RN12 | `rn_12_the_late_settlement_of_a_hold_...`, `a_settlement_takes_every_try_that_carries_its_hold_out_of_the_index_...`, `rn_12_a_restart_reads_the_open_tries_only_...`, `rn_12_the_pages_of_a_run_tree_...` |
RN13 | `rn_7_the_line_of_tries_is_walked_once_each_in_the_order_of_its_links_however_long_it_is` |
RN14 | `rn_9_a_parked_try_woken_after_a_reopen_goes_on_as_the_same_try_...` |
RN15 | in part: the act and the Grant are bound at the first try and used again | other bindings of an executor are a pack's
RN16 | the tests of `tests/read_coverage.rs` | through the Gate only once it calls `record_served` and hands what was asked
RN17 | `rn_1_a_claim_that_lapsed_before_its_start_goes_back_to_ready`, `a_journal_entry_is_written_once_...` |
RN18 | `rn_6_a_try_ends_only_on_the_machine_that_ran_it`, `rn_6_an_end_is_carried_by_the_signature_...`, `a_child_runs_under_its_roots_fence_...` |
RN19 | `enqueue_and_start_makes_a_send_two_commits`, `rn_1_rn_2_claim_and_start_is_one_batch_...` |
RN20 | `rn_2_try_n_plus_1_is_made_only_after_try_n_is_closed`, `rn_7_a_take_over_is_a_new_try_under_the_next_fence_...` |
RN21 | fell away | `OPEN[B2-01]`, chapter 2: a cutoff per attempt is not decided (run-40)
RN22 | fell away | a ration over `ready`, off by default, is a pack's policy (run-39)
RN23 | `a_missing_try_and_a_try_that_does_not_read_are_told_apart_and_neither_is_run`, `a_refusal_for_a_row_that_does_not_read_names_the_kind_of_row_and_nothing_of_its_content` |
RN24 | `rn_3_...`, `rn_13_no_effect_outside_without_the_standing_fence_and_a_live_lease`, `an_executor_whose_lease_ran_out_delivers_nothing_also_before_it_has_seen_the_take_over`, `one_outcome_is_delivered_at_most_once_...` |
RN25 | `runs_keys_are_valid_declarations_that_refuse_no_work_and_the_home_goes_first` |
RN26 | fell away | `OPEN[B18]`, chapter 8 (run-41)

The names with `...` are cut. Every name in the table was looked up in the crate's tests in this run and exists; which
old fix each test holds is the third run's mapping, with this run's tests added.

## Core wave, fifth run (Tue 1 Dec 2026)

One subject: owed work has one executor (card T12: "the mark is work in Run: one executor, behind the fence"), also
across machines. Every public signature another crate uses is unchanged; the new moves stand beside.

### Built

- **Who may take** (`executor.rs`: `Home`, `take_over_as`, `take_again_as`; `owed.rs`: `deliver_outcome`). Work wanted
  once, which today is the outcome owed to a pack (`run.tell_the_pack`), is taken over, taken again and delivered by the
  home machine in force and by no other (card T13: "a job wanted once always has its machine"; card T26: the old home is
  frozen until the next home has adopted). "Is this machine the home in force" is a value handed in (`Home`), whose
  default is "no": `take_over`, `take_again` and `outcome_delivered` keep their signatures and hand nothing, so for owed
  work they refuse with `run.home_machine_only`, whatever this machine's copy of the lease says. Other kinds of work are
  untouched. The home moves only by the hand-over, so two machines never both name themselves under the next fence number.
- **The landing** (`owed.rs`, `deliver_outcome`). The delivery's batch expects the try, the work's row (which holds the
  executor's lease) and the index entry exactly as the judgement read them. A renewal, a take-over, a cancel or another
  delivery that lands in between changes one of them, and the Store refuses the delivery at the commit.
- **Let-go against delivery** (`owed.rs`: `let_outcome_go`, `LetGo`, `let_go_asked`). The mark is the index entry, and
  each of the two final ends is the commit that deletes it under its expected version: of a let-go and a delivery
  judged on one view exactly one lands. On a machine that is not the home a let-go is a request (`LetGo::Asked`): it
  cancels that copy of the work's row, which travels, and ends nothing. The home's tick finds it (`let_go_asked`) and
  settles it; a delivery that landed on the home first stands on every copy, because a result that landed outranks a
  cancel when two copies of the row meet. `outcome_no_longer_owed` keeps its signature and gives a request's batch.
- **One helper** (`tries.rs`, `deleted_if_here`): the one way an index entry of the Run leaves (`hold_settled` and the
  owed outcome's entry); `settled_in` reuses the scan of `tries_with_a_hold`. Both from the second reader.
- **The old-fix ids in the tests**: 22 of the 26 properties of brief 17 are now named in the doc comment of each test
  that holds them (`Old-fix property RN<n>: ...`); RN15 is held in part and RN21, RN22 and RN26 fell away (the table in
  "Core wave, fourth run"). A test's name keeps the id of the design's invariant (`rn_2_...` is RN-2 of step 3), which
  is another numbering.

### What two Stores that have not met still allow

A copy of the old home's Store that has not learned of the hand-over (the old home itself, or its restored image) still
reads itself as the home in force and can deliver once more under a lease that is live on its own rows.
Card T26's freeze covers it (the old home serves nothing from the hand-over until the next home has adopted), and for a
restored image RP-12 (`from_image`: a try that came with the image is not claimed before the copy has joined).

### For the Gate's builder (the calls only the Gate can make)

- `core-gate/src/tick/waits.rs:61`: `for (try_id, signal) in core_run::waking(&view, &entries, pass.now()) {` becomes
  `for (try_id, signal) in core_run::waking_by_commit(&view, &entries, pass.now()) {` (the `view` there is the Store's
  snapshot, a whole view; nothing else changes on that line).
- The home, once per tick, from Machine's fold as it stands at the moment of the tick:
  `let home = if machines.home() == Some(here.machine) { core_run::Home::ThisMachine } else { core_run::Home::default() };`
  and, while a hand-over has frozen this home, `Home::default()`. It is handed to
  `core_run::take_over_as(&view, &here, home, work, &machines, wait_ms, lease_ms)`,
  `core_run::take_again_as(&view, &here, home, work, lease_ms)` (`core-gate/src/effect/step.rs:287` hands nothing today,
  which is right for a send) and to the two calls below.
- `core-gate/src/tick/markers.rs:635` (`outcomes_owed`): the entry's own commit is joined with
  `core_run::deliver_outcome(&view, &here, home, request_key, at, &holder)?`; where that call refuses, the entry's batch
  does not land. First in the same drain: for each key of `core_run::let_go_asked(&view)`, land
  `core_run::let_outcome_go(&view, &here, home, &key)?.batch()`.
- A let-go by a holder, and a pack removed: `core_run::let_outcome_go(&view, &here, home, request_key)?`; the receipt
  says "ended" only for `LetGo::Ended`, "asked" for `LetGo::Asked`, and nothing new for `LetGo::NotOwed`.
- The delete of the index entry must travel (`core-replica/src/merge.rs:219`, `mark_delete`): join it to the commit of
  `deliver_outcome` and of `LetGo::Ended` when the local entry exists. Run deletes only its own copy.
- `core-gate/src/effect/step.rs:628`: the commit that records an outcome calls
  `core_run::owe_outcome(&view, &here, OwedOutcome { request_key, place, named, started_under }, lease_ms)`.
- `core-gate/src/effect/step.rs:643`, `tick/settle.rs:39`, `receive.rs:577`, `call.rs:658`: the batch that settles a
  hold goes through `core_run::settled_in(&view, hold, batch)` before it lands.

### Points

run-56 | CROSS-NOTION | heavy | Machine's fold has a home (`MachinePart::home`) and no value for "frozen by a hand-over" (card T26). Until it has one the Gate can hand only "the home"; the freeze is then not in the value.
run-57 | CONTRACT-GAP | medium | The machine that records an outcome is the executor at fence 1 also when it is not the home. It never delivers; the home takes the work over when that first lease has run out. A shorter first lease for that case is the Gate's choice at `owe_outcome` and is not tested here.
run-58 | CONTRACT-GAP | medium | "Work wanted once" is told by the kind's name (`run.tell_the_pack`), not by a field of the kind: a second kind wanted once needs a field on `WorkKind`, which is a new item of a stored form.
run-59 | CONTRACT-GAP | light | A home that holds the work's row and not yet its index entry can deliver (no entry is deleted) and its let-go is a request to itself, settled when the entry arrives. An entry that arrives after the delivery is taken out by `let_outcome_go` (`LetGo::NotOwed`).
run-60 | CONTRACT-GAP | light | The claim and the start of an owed try do not ask for the home: a machine that is not the home can run the pack's entry, and its commit is refused at `deliver_outcome`. The Gate drains `outcomes_owed` on the home only.
run-62 | CONTRACT-GAP | medium | A home that is not named for the owed work (it does not hold the pack's body) cannot take it over (`run.not_named`), and no other machine may: the outcome stays owed until the home is named or the home moves.
run-61 | FAULT | light | The property over two machines (`tests/owed_property.rs`) did not fail when `take_again_as` lost the home rule: the path needs many moves in one order. That door is held by the test `owed_work_is_taken_by_the_home_machine_and_by_no_other_...`.

### Meter places added

- `deliver_outcome`: deliveries refused because this machine is not the home; deliveries refused as stale at the commit
  (counted by the Gate where the Store refuses the batch).
- `let_outcome_go` and `let_go_asked`: requests made, requests waiting on the home, how long a request waits.

### Tests added (each proves a promise or a door), all in `tests/owed_home.rs`

- `owed_work_is_taken_by_the_home_machine_and_by_no_other_whatever_its_copy_of_the_lease_says`: the old executor on its
  stale row takes nothing and delivers nothing; a caller that hands nothing is refused; the next fence is made once.
- `a_delivery_whose_lease_changed_since_its_judgement_does_not_land`: a renewal, then a take-over, between the judgement
  and the commit.
- `of_a_let_go_and_a_delivery_judged_on_one_view_exactly_one_lands`: both orders.
- `a_let_go_on_a_machine_that_is_not_the_home_is_a_request_that_the_home_settles`: the delivery first, and the request first.
- `on_one_store_an_owed_outcome_has_one_final_end_whatever_the_order_of_the_moves`: a property over takes, deliveries,
  let-gos, take-overs, renewals and late landings of two machines on one Store. It found a second final end in the
  first form of `let_outcome_go` (a let-go made again after the mark had ended); the case is kept in
  `proptest-regressions/tests/owed_home.txt`.

And one in a file of its own, `tests/root_settles.rs`, for an old-fix property whose mapped tests held only parts of it:

- `only_the_executor_that_stands_ends_a_roots_work_and_its_hold_is_settled_only_after_that_end_is_recorded` (RN18): while
  a paid try runs nothing is there to settle; after its end the index names the try with the hold it recorded at its
  start; an executor that another machine replaced ends nothing, so nothing of it is settled.

Changed with the rule, names kept: the three tests of the owed outcome in `tests/fourth_run.rs` and the property of
`tests/owed_property.rs` hand the home; the property's model now has a home, moves it at a take-over, and lets a
machine take its own work again on a stale row at any moment.

## The fan-out: a held firing armed again (need TAG-N7), refused work of a pack (audit M33)

- run-16 | FAULT | heavy | resolved in the Schedule: a row armed again under its start marker keeps `next_due`, so `started_occurrence` finds the work of the firing in flight (waits, then answers), and a failed one is fired again as the same work; `tests/armed_again_under_a_marker.rs`.
- M33 | FAULT | heavy | mended, and mended again after its second reading: a try of a pack's work that was REFUSED with a cause the core does not try again takes the queued row out of the index (`pack_try_ended`; `pack_work_left_behind` on the other machines), and the same kind and key enqueued again by a body's own answer on the executor's machine is the ask for its next try (`enqueue_pack_work`, `asked_again`: `next_try` for the asker, recorded under the act that asked, not run before the moment the refused try named). A try that LANDED and asked for a next one of a kind that is not taken again is not safe to repeat: the work keeps its queued row with what the try left, and its key enqueued again makes nothing; `tests/refused_pack_work.rs`. Ruled after the reading of that mend: the enqueue is NOT refused (a refusal ended the person's whole act, for the life of the pack); the batch is empty, the act goes on, and the reason is a value, `pack_work_not_asked_again` (`run.not_safe_to_repeat`).
- M33-2 | CONTRACT-GAP | medium | ruled: the ask again is made on the executor's machine only (RN-13), and a hook's enqueued call asks nothing. Ruled again after the reading: on any other machine the enqueue makes nothing and is not refused (a refusal took the verb away on every other machine while the work stood failed); `pack_work_not_asked_again` gives `run.not_the_executor` there as a value. Door: the proofs host's `failed_work_posted_again_on_a_machine_that_did_not_run_it_lands_there_and_enqueues_nothing`.
- M33-3 | FAULT | light | mended at Run's edge: a machine that holds an older failed copy of the work's row and gets the queued row of a later ask before the work's new row took that queued row away at its tick (`pack_work_left_behind`). The queued row of an ask names the try it was queued for, and a copy that knows fewer tries takes nothing away. Shown with the two rows carried by hand; whether Replica lands two rows of one commit apart was not looked at.
- M23 | FAULT | medium | mended: `settle` kept the stronger outcome of the two copies, so an older copy put a failure back beside the try a person asked for, and under a later stamp it won the whole row; now, under one fence, the copy that knows the later try stands, and a failure or a write-off that the other copy's later try came after does not count (a cancel and a done are never lost); `tests/outcome_and_a_later_try.rs`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: on a restored copy that has not joined, no due row that came with the image is started. Guard: `tests::rp_12_on_a_copy_that_has_not_joined_no_work_that_came_with_the_image_is_claimed`. Break: in `src/due.rs`, `may_claim_here`, `may_claim(item, job, here, machines, home, !copy.joined && came_with_image(view, item, copy))` becomes `may_claim(item, job, here, machines, home, false && !copy.joined && came_with_image(view, item, copy))`.
- **read/write beyond grant**: Cancelled work is never taken over for a new try on another machine after the lease runs out. Guard: `tests::a_cancelled_work_is_never_taken_over_after_its_lease_runs_out`. Break: in `src/executor.rs`, `refuse_if_over`, `Some(crate::WorkOutcome::Cancelled) => Err(Refusal::new(words::CANCELLED, "the work was cancelled (RN-14)")),` becomes `Some(crate::WorkOutcome::Cancelled) => Ok(()),`.
- **read/write beyond grant**: No effect outside the vault is sent after the executor lease has run out, even if the claim lease lives. Guard: `tests::no_effect_goes_out_after_the_executor_lease_runs_out`. Break: in `src/executor.rs`, `may_act`, `if !executor.lease_live(now) {` becomes `if false && !executor.lease_live(now) {`.
- **read/write beyond grant**: Of two copies under one fence, the copy that knows the later try stands, whatever stamp the older copy carries. Guard: `tests::outcome_and_a_later_try::a_copy_that_knows_a_later_try_stands_under_an_earlier_stamp`. Break: in `src/executor.rs`, `settle`, `(row.executor.map_or(0, |e| e.fence), after(row), stored.stamp.when, stored.stamp.machine, stored.version())` becomes `(row.executor.map_or(0, |e| e.fence), stored.stamp.when, stored.stamp.machine, stored.version())`.
- **read/write beyond grant**: A signed end proves the end of the exact try, at its fence, on its machine. Guard: `tests::second_pass::an_arriving_end_is_carried_only_by_the_runners_signed_end_of_that_try`. Break: in `src/signed.rs`, `check_signed_end`, `if (latest.id, latest.fence, latest.machine) != (claim.try_id, claim.fence, claim.machine) {` becomes `if false && (latest.id, latest.fence, latest.machine) != (claim.try_id, claim.fence, claim.machine) {`.
- **read/write beyond grant**: An arriving end is carried only by a verdict signed by the machine that ran the try. Guard: `tests::second_pass::an_arriving_end_is_carried_only_by_the_runners_signed_end_of_that_try`. Break: in `src/signed.rs`, `signed_by_the_runner`, `if verdict.signer != verdict.claim.machine {` becomes `if false && verdict.signer != verdict.claim.machine {`.
- **read/write beyond grant**: A holder's move must name the fence number its try runs under. Guard: `tests::a_holder_move_that_names_another_fence_changes_nothing`. Break: in `src/tries.rs`, `holder_moves`, `if at.fence != tr.fence {` becomes `if false && at.fence != tr.fence {`.
- **read/write beyond grant**: A try stopped by a take-back of its Grant lands nothing. Guard: `tests::a_revoked_try_lands_nothing_when_its_grant_was_taken_back`. Break: in `src/tries.rs`, `result_lands`, `Ok(Landing::UnderOwnerWhoGave(giver)) }` becomes `Ok(Landing::UnderOwnerWhoGave(giver)) } (Some(ClosedAs::Revoked), GrantNow::TakenBack) => Ok(Landing::UnderStarter),`.
- **cash leaves**: A started job whose kind may not be taken again is not fired again by the back-off. Guard: `tests::second_pass::a_started_job_that_may_not_be_taken_again_is_not_fired_again`. Break: in `src/due.rs`, `fired_again`, `if !row.kind().may_be_taken_again && !never_started(view, &latest) {` becomes `if false && !row.kind().may_be_taken_again && !never_started(view, &latest) {`.
- **cash leaves**: A try whose fence no longer stands changes nothing and passes no fence check. Guard: `tests::fence_check_refuses_a_try_whose_fence_no_longer_stands`. Break: in `src/executor.rs`, `fence_stands`, `if executor.machine != here || executor.fence != tr.fence {` becomes `if executor.machine != here || false && executor.fence != tr.fence {`.
- **cash leaves**: Of two claim-and-start batches built from one view exactly one lands. Guard: `tests::second_pass::of_two_claim_and_start_batches_from_one_view_exactly_one_lands`. Break: in `src/one_commit.rs`, `claim_and_start`, `Ok(loaded .expect_unchanged(Batch::new()) .expect(ready_key(try_id), Expected::Present) .expect(journal.clone(), Expected::Absent)` becomes `Ok(Batch::new()`.
- **cash leaves**: Paid work is claimed and started only with a hold whose state is held for that act. Guard: `tests::a_paid_try_is_claimed_and_started_only_with_a_hold_that_is_held`. Break: in `src/paid.rs`, `hold_for`, `if hold.state != HoldState::Held {` becomes `if false && hold.state != HoldState::Held {`.
- **cash leaves**: An unconfirmed try of a kind that may not be taken again is not taken again without a person. Guard: `tests::second_pass::an_unconfirmed_try_of_a_kind_that_may_not_be_taken_again_gets_no_next_try`. Break: in `src/recovery.rs`, `take_again_unconfirmed`, `if !kind.may_be_taken_again {` becomes `if false && !kind.may_be_taken_again {`.
- **cash leaves**: Of two claims built from one view exactly one lands. Guard: `tests::of_two_claims_from_one_view_exactly_one_lands`. Break: in `src/tries.rs`, `claim_under_grant`, `Ok(loaded .expect_unchanged(Batch::new()) .expect(ready_key(try_id), Expected::Present)` becomes `Ok(Batch::new()`.
- **cash leaves**: The core makes no next try of a kind not declared may-be-taken-again. Guard: `tests::the_core_makes_no_next_try_after_a_lapse_of_a_kind_that_may_not_be_taken_again`. Break: in `src/tries.rs`, `next_try_as`, `if !row.kind.may_be_taken_again || latest.state == TryState::WrittenOff || !tried_again {` becomes `if latest.state == TryState::WrittenOff || !tried_again {`.
- **cash leaves**: A try that is still running is not closed as unknown to make the next try. Guard: `tests::second_pass::next_try_after_unknown_refuses_a_try_that_is_still_running`. Break: in `src/unknown.rs`, `next_try_after_unknown`, `if tr.state != TryState::Unconfirmed {` becomes `if false && tr.state != TryState::Unconfirmed {`.
- **cash leaves**: An effect sent again after an unknown outcome goes only under the same act id the work started under. Guard: `tests::second_pass::an_idempotent_resend_under_another_act_is_refused`. Break: in `src/unknown.rs`, `next_try_after_unknown`, `if act != row.started_under.act {` becomes `if false && act != row.started_under.act {`.
- **sole-copy data lost**: An unconfirmed try is answered Wait, never Finish, by the Schedule. Guard: `tests::an_unconfirmed_try_is_answered_wait_by_the_schedule`. Break: in `src/due.rs`, `answer_for_schedule`, `if row.open_try().is_some() {` becomes `if false && row.open_try().is_some() {`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[run-23]** `core/core-run/src/read_coverage.rs:26`: key-ordered set positions are not recorded on served rows yet.
