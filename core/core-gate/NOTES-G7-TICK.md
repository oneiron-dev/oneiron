# core-gate, module G7-tick (`Gate::tick`): notes of the builder

Builder: Claude Opus 5.5, wave 4, Sun 29 Nov 2026. Copy: `build/w4/g7-tick/core`. Files: `src/tick.rs` and
`src/tick/{markers,due,waits,settle,upkeep,tests}.rs`. Nothing else in the copy was changed. Read: step 2 parts 4.4, 3.11;
step 3 parts 1.3, 1.12, 1.14, 1.15, 1.17; DESIGN.md 3.14, 3.15; Muse's C.3; the notes of Schedule, Run, Check-in, Memory,
Replica (both parts), Vault, Grant, People, Line, Store, Secret, Pack, and G2, G4, G5.

## Built

- **The seam as fixed**: `TickBudget`, `TickReport`, `Gate::tick(times, budget)`. Inside: `tick_with(gate, times, budget,
  core_jobs)` (the same tick with another table of core jobs, for tests), `STEPS` (the ordered list), `Pass` (the times, the
  budget, the report), `CoreCommit` and `land` (one commit of the core's own work, through `commit::commit_at`, with its
  receipt "applied"). A step that fails puts its refusal in the report and the next step runs.
- **The steps, in order** (`tick.rs`, `STEPS`):
  1. `joined`: the marker `replica.made_current` (the join landed): the Gate's copy state is read again from Replica's row
     and the marker cleared. Every later step reads `gate.copy` as it then is.
  2. `markers`: the families of `markers::MARKERS`, in this order: `pack.rebuild_verb_table` (`open::rebuild_tables`, called
     once for all markers, then all cleared in one commit); `vault.retry_held` (`fold::retry_held`, the steps' batches joined
     into ONE commit with every marker it read cleared; the folded state the steps leave is put on the Gate at the landed
     commit number, since the commit door folds only the plan's own acts); `checkin.settled` (the ask read; `call::resume_held`
     on a go, `call::drop_held` otherwise, with the ask's closing word or `gate.ask_denied`); `memory.index.vector`
     (`vector_fill` through the embedder port: Filled, the batch and the clear in one commit; NothingOwed, the clear;
     NoAnswer, nothing; no port, nothing); `memory.index.owed`, `replica.index_arrival`, `replica.index_owed` (`index_arrived`
     with the table of kinds, plus the clear); `memory.erase.purge` (`core_memory::purge`, retried until it lands);
     `checkin.notice` (`notice` to the notifier; cleared when sent, or when there is no port: the host lists the asks);
     `gate.intent_open` (`effect::work`, called once). One commit per marker (ST-3 isolation; Memory's index batches must not
     be joined), each clearing the token it took.
  3. `due`: `core_schedule::due` at the authority moment, in due order; for each row whose job is in
     `tables::jobs_for_schedule` (the core's and those of packs that run here, PK-4): past its window, `lapse` and one line
     in the report (SC-3); `may_claim_here` (waiting for the join and the home machine's own jobs are left quietly); commit A:
     `claim_due` (Schedule's `start` first, then Run's claim, one batch); commit B: Run's `start` with the armer's Grant looked
     up again (revoked: the try closes and the answer refuses the row, SC-7, C35); the firing: a pack's job through
     `call::run(gate, req, Origin::Job { pack, job, work }, times)`, a core job that is not a verb through its move in
     `due::CORE_JOBS` (commit C); commit D: Run's `end` (done, or failed with the refusal's word), or `park` on the held act's
     row when the call was held. Then, for EVERY row whose start marker is written, Run's `answer_for_schedule` and
     `schedule_answer_batch`: `finish` with the next due time, `fail` with the back-off, `refuse`, or wait (schedule-4). That
     last part also closes what a crash or an earlier tick left started.
  4. `waits`: the Gate's own feed reader (`gate.tick.waits`): no cursor or a gap, `Op::Resync` to the newest commit (a gap is
     told in the report); else one page to Run's `waking`, each try woken with `wake`, and the page acknowledged in the same
     commit (`Op::Acknowledge`, carried in `plan.arrived`). A page cut by the budget is not acknowledged and is read again.
  5. `lapsed`: Run's `lease_over` for every open try of this machine whose claim's lease ran out (reclaimed, or marked
     unconfirmed; an unconfirmed try has no lease and is never picked up again); then `stood_down` and `stand_down` (RN-12).
  6. `settle`: Line's `settle_late` for a hold still held whose try ended done; `lapse`: Grant's `lapse_due`, and for each
     such Grant a lapse entry (`grant.act.lapse`) signed by this machine's key after every head of the log, folded in its
     commit; `lend_cutoff`: every open lend past its cutoff ended by Secret's `end`, with its clean-up owed by marker.
  7. `store`: `prune_feed(now, store.feed_retention_ms in force)` and `compact_when_larger(64 MiB)`.
  8. `next_wake`: now when the budget ran out (`more`); else the earliest moment after now among Schedule's `next_wake`, the
     next due row this machine may run, the next lease end of its tries, the next lend cutoff, the next end of a Grant.
- **The core's jobs that are not verbs** (`due::CORE_JOBS`): `checkin.rung_wait`, `checkin.cutoff`, `checkin.window` (all
  three: `ask_of_due` then `on_due`); `replica.retry_exchange` (`units_for(peer)` sent through `ports.path`). A test checks
  that every job the core declares has a move and the table names no other.
- **Budget**: one step per marker drained, per due row fired, per try woken, per lapsed claim, per hold settled, per Grant
  lapsed, per lend ended. `retry_held` and the table rebuild are one step each. Run's answer to the Schedule is part of the
  firing that started it and takes nothing. The store's upkeep and `next_wake` always run.
- **Tests** (19, all pass): the steps' order; every marker of the workspace drained once or named once as not drained; every
  core job has a move; a vector marker filled and cleared in ONE commit (the vector row's stamp basis is the drain's receipt);
  with no embedder it stays; ST-3 with an index marker and a vector marker (the old token clears nothing, nothing lands, the
  new marker drains next tick); a settled ask reaches `resume_held` (go) and `drop_held` (deny), and an open ask calls
  nothing; the catalogue marker reaches `rebuild_tables` once for two markers; the join lands from Replica's row and the
  image's work starts in the same tick; SC-6 a due core job runs once as a Run with work outcome done, SC-2 next due 100,
  SC-1, SC-8 not before 100, `next_wake` 100, the next occurrence once; SC-2 a job that missed six occurrences (0 to 500,
  down until 550) runs once, next due 600; GA-10 an image's due row is not claimed (no start marker, no work) while the
  copy's own row runs and index work drains, and it runs once the copy has joined; a core job with no move; SC-9 a job taken
  again backs off and its next firing is the same work's try 2; RN-8 a parked try wakes once when its row is in the feed;
  ST-8 the reader resyncs after a change of the kinds known; RN-4 a lapsed claim closes, a started one becomes unconfirmed
  and is never started again; the budget stops the tick, says `more`, wakes now, and the next tick finishes.

## Stubs reached in this copy (for the joined tests after the merge)

`call::resume_held` (test `a_settled_asks_marker_reaches_resume_held_and_stays_while_it_is_not_built`: one refusal
`gate.not_built` whose text names resume, marker NOT cleared, same token), `call::drop_held` (the deny test, same),
`open::rebuild_tables` (called once for two markers, both kept). `call::run` is reached only by a pack's job: no test here
has a pack (a pack job's firing fails with `gate.not_built` and, not taken again, ends its occurrence). `effect::work` is
called when `gate.intent_open` markers exist; no test writes one (its intents are G7-effect's rows). After the merge the
lead should run the same tests with the real bodies: the settled marker must then be cleared, the catalogue markers too.

## Not built as designed

Each id is marked in the code on one line (`rg 'TRIAL\[gate-g7-tick'`).

- **gate-g7-tick-1** Two clocks. Schedule's notes and SC-8 put due times on the recording clock, Run's `Here.now` is "this
  machine's recording clock", and `Times` says a wait and a lease are on the authority clock; the brief says `due` at
  `times.authority`. Built: the authority moment for every move of the tick (`due`, `start`, Run's leases, Check-in's
  `on_due`), so the Schedule's `due` and its `start` read one moment; the recording clock only stamps rows and moves the
  feed cursor.
- **gate-g7-tick-2** The core's own upkeep (a marker drained, a feed acknowledged) has no place and `Origin` has no form for
  it. Built: the log's place (`core_vault::log::log_place()`, as Replica's copies do) and `Origin::Job { pack: core, job:
  <the work's name>, work: <an id of it> }`; the actor is this machine (`Holder::machine`), under no Grant.
- **gate-g7-tick-3** `fold::retry_held` takes every marker of `vault.retry_held` at once: the budget counts it as one step.
- **gate-g7-tick-4** The fixed `resume_held(gate, held, times)` commits the resumed act itself and takes no marker, so the
  marker `checkin.settled` cannot be cleared in the act's commit (the brief's "its batch committed with the marker cleared in
  the same commit"). Built: cleared in a commit of its own once the answer says the held act is over (done, held again,
  refused with a receipt, or `gate.held_act_gone`); any other refusal keeps it. A crash between the act and the clear is
  carried by GA-4 (the next resume finds the act admitted and the marker goes). The seam would need a `Marker` argument.
- **gate-g7-tick-5** Memory's writer has the classes human, agent, outside; none for the core's own upkeep. The retried purge
  is written by this machine as `Outside`.
- **gate-g7-tick-6** No Setting key holds the lease of a try (Run's notes). A constant, 60 s.
- **gate-g7-tick-7** "Each occurrence is judged again when it fires" (ARCH-0086 1.3, SC-7) for a core job that is not a verb:
  there is no verb, no power and no Grant to judge. Built: the only judgement is the armer's Grant at Run's `start` (none for
  a row the core armed); the move runs as this machine for the core. A pack's job is judged by `call` itself.
- **gate-g7-tick-8** `CallReq.presented` must hold a proof and a job presents none. Built: `Presented::OneMachine`, which
  `call` must read under `Origin::Job` as "no person": the act runs under the pack's own Grant or the armer's.
- **gate-g7-tick-9** A job's act held for an ask parks its try on the held act's row, whose key is `call.rs`'s. Built as
  `RowKey::by_id(gate.held, HeldId)`.
- **gate-g7-tick-10** Schedule's `started` gives a row's key and the moment of its start, not the occurrence, and Run's
  `work_of_due` takes a whole `DueItem`. Built: the work id made again by Run's rule from the row's `next_due`
  (`due::work_of`); if Run's rule changes, this adapter must too.
- **gate-g7-tick-11** After a gap in the feed (pruned past an idle cursor, or cut by a change of the kinds known, store-20), a
  wait whose signal fell into the cut is never woken: Run's `waking` takes feed entries only, and ST-8's "take a fresh state"
  has no meaning for a wait. Built: resync and go on; such a try stays parked until its row changes again. Every pack install
  that changes the kinds known causes this.
- **gate-g7-tick-12** Line's `settle` (the effect confirmed) and `settle_late` (a receipt for a hold whose outcome was
  unknown) cannot be told apart at `tick`: nothing records that a try's outcome was unknown before it was confirmed. Built:
  `settle_late` (as the brief says) for every held hold whose try ended done. Its source of truth is Run's try; an outcome
  recorded by G7-effect's intent rows is not read here.
- **gate-g7-tick-13** The custody rows' keys are private to `core_body/secret.rs`; the lend cutoff makes them again by the same
  rule (`RowKey::by_id(secret.lend | secret.custody, id)`). The custody receipt `Ended` that Secret's `end` gives is dropped:
  the Gate's receipt has no place for it.
- **gate-g7-tick-14** The Store asks for a compaction threshold Setting in bytes; no key is declared (gate-g2-3). A constant,
  64 MiB.
- **gate-g7-tick-15** Schedule's `next_wake` names only rows that wake a stopped vault (a Check-in rung's wait is not one), so
  a host that sleeps until it would miss them. Built: the earliest of it and of the other due times (see step 8).
- **gate-g7-tick-16** Replica's `may_run(view, Claim)` refuses EVERY claim on a copy that has not joined, the join's own retry
  included (RP-12 as Replica built it); Schedule (`may_start_on`) and Run (`may_claim_here`) leave out only what came with
  the image, which is GA-10 and the brief. Built: Schedule's and Run's rule; `may_run` is not asked for claims. One of the two
  must go.
- **gate-g7-tick-17** Resolved in the mail wave (card T17): a job's declaration says that money may leave for it
  (`JobDecl.paid`), and the tick takes the hold of such a firing before its work is claimed (`tick/due.rs`, `paid_hold`),
  through the call door's own steps up to the hold (`call::hold_before`). The claim is asked before the hold, a firing
  that would wait for an ask is refused `gate.paid_firing_would_wait`, a hold of a firing that then did not run is given
  back, and the repeat of a landed act is claimed with its spent hold. The mark is gone.
- **gate-g7-tick-18** RN-6: "A receipt it signs" for a try's end. The commit door's `Receipt` has no signature: written unsigned.
- **gate-g7-tick-19** Replica's `replica.retry_exchange` is declared with `JobDecl::new`, not "may be taken again", so by Run's
  rule a failed try ends the occurrence and the one-time row is removed: the back-off and `arm_retry`'s count of tries never
  act on a failure (a peer that stays unreachable gets one retry per arming). Check-in's three jobs are the same.

## The trial points the brief asked for, plainly

1. **Markers nobody drains, jobs nobody declares.** Five markers are written and drained by no one: `run.ask_stop` (no port
   reaches the worker that holds a try), `schedule.notice_firing_refused` (the notifier takes only Check-in's notice of an
   ask), `secret.lend_cleanup` (no sandbox port can say the clean-up was seen done; `cleanup_seen_done` never runs, so an ended
   lend's row stays for good), `memory.erase.sweep` and `memory.erase.carry` (see the table). Three due rows have no job:
   People's way back by sign-in (`land_way_back` never runs, so a recovery by sign-in never lands), an invitation's end
   (`run_out` never runs; an invitation lives until accepted, declined or withdrawn), Memory's erase sweep. People cannot name
   `JobDecl` (G2), and nothing declares one on its behalf. So in the workspace as built: an erase is never complete on this
   machine, never carried to another, and a recovery by sign-in never completes.
2. **The two retry mechanisms.** Run's rule ("the Schedule says when, the Run says whether") holds here and is shown by test:
   a job taken again backs off by the Schedule and its next firing is the same work's next try. But it has a consequence the
   design does not state: SC-9 ("a failure makes the next due time later") applies only to jobs declared "may be taken
   again". A failure of any other job ends its occurrence (`finish`), the failure count is reset, and a one-time row (a
   rung's wait, a cutoff, a Replica retry) is removed. No core job is declared "may be taken again", so for the core's own
   jobs the back-off never acts (test `a_core_job_with_no_move_...`; gate-g7-tick-19).
3. **What "judged again as it fires" is judged under for a core job that is not a verb**: nothing but the armer's Grant at
   Run's `start`, and the core arms all four core jobs, so nothing (gate-g7-tick-7).
4. **One tick, many commits.** A tick cannot be one commit. Every lower move expects the rows exactly as it read them
   (Schedule's SC-1 helper, Run's run-8, Memory's index counts), so each move must be built on the snapshot after the
   previous commit; RN-1 wants "started" to land before the work exists; `call::run` commits the act itself; and one stale
   batch would refuse the whole tick. A firing is four commits (claim, start, the act, end) plus the answer to the Schedule:
   five receipts, which travel. Every marker is a commit and a receipt. A tick that did work makes, on the next tick, one
   more commit that acknowledges the feed. What a crash between them leaves:
   - after the claim, before "started": the lease runs out, the try never began and lapses (run-2). For a job not taken
     again, Run answers `Finish`: the occurrence is over without having run. **A Check-in rung's wait is lost this way**
     (its one-time row is removed and the ask stays at that rung until its cutoff, or for good without one).
   - after "started", before the act or before its end: `after_restart` (at `open`) or the lease makes the try
     **unconfirmed**, which is never started again by itself and makes Run answer `Wait` for ever: the due row stays
     started, `due` never offers it again, and **a repeating job stops for good** until an Owner writes the try off. For a core
     job whose whole effect is a commit inside the Store, that is too strong: the journal and the act's commit could tell.
     Declaring the core's jobs "may be taken again" (as C12 requires for a home-machine job) would end both cases; it is the
     lead's decision, in `tables.rs` or in each notion's `jobs()`.
   - after the end, before the answer: the next tick's answer step finishes the row (schedule-4).
   - a marker's batch and its clear are one commit: nothing between. The settled ask's clear is the exception (gate-g7-tick-4).
5. **The order of step 2's row against the order the lower crates force.** Step 2 reads "Schedule and the markers → Run
   (claim) → `call` → Schedule (the next due time) → Line". The crates force four refinements, all built: (a) Schedule's
   `start` and Run's claim are ONE batch, start first (`claim_due`); (b) Run's `start` ("started" in the journal) must land
   BEFORE `call`, because `call::run` is the act's commit; Run's notes list "`call` → `start`", which fits only a `call` that
   judges without committing; (c) Run's `end` must land before Schedule's next due time: Run's answer reads the closed try;
   (d) Line's settle reads the try's end, so it comes after. Inside the markers, the tables (`pack.rebuild_verb_table`) and
   the fold (`vault.retry_held`) come first, because a resumed act and a firing are judged under them; Muse's C.3 has the
   table first too, and puts the vectors last. The brief lists `checkin.settled` first; built after the two.

## Every marker and due job in the workspace

Found with `rg 'WORK_'`, `rg 'Batch::owe\(|\.owe\('` and `rg 'JobDecl'` in `crates/`.

| Marker | Written by | Drained in this tick by |
|---|---|---|
| `checkin.settled` | Check-in: `answer`, `on_due` (let go, window, go ahead), `withdraw`, a replacing `open` | step 2: `resume_held` on a go, `drop_held` otherwise; cleared after (tick-4) |
| `checkin.notice` | Check-in: `open`, a climb | step 2: `notice` to the notifier |
| `vault.retry_held` | Vault: `append` of an act a held act waited for; `wake_for_signer` | step 2: `fold::retry_held`, one commit |
| `memory.index.vector` | Memory's `Upkeep`, every write of a kind with a vector | step 2: `vector_fill` via the embedder |
| `memory.index.owed` | Memory: `restore` | step 2: `index_arrived` |
| `replica.index_arrival` | Replica: `receive` of a row | step 2: `index_arrived` |
| `replica.index_owed` | Replica copies: an archive brought in | step 2: `index_arrived` |
| `replica.made_current` | Replica copies: both joins | step 1: copy state read again, cleared |
| `memory.erase.purge` | Memory: `erase_begin` | step 2: `core_memory::purge` |
| `memory.erase.sweep` | Memory: `purge` | NOTHING: no job for the sweep (memory-7) and nothing can say the old carriers were swept, so `sweep_done` never runs |
| `memory.erase.carry` | Memory: `purge` | NOTHING: Replica's flow (`who_else_holds`, `carry_erase`, the path, `retry_exchange`, `erase_progress`) needs the reachable peers, which no port says, and Memory's confirmation, which waits for the sweep. Left to build |
| `pack.rebuild_verb_table` | Pack: install, switch, remove | step 2: `open::rebuild_tables` once, all cleared |
| `secret.lend_cleanup` | Gate's `core_body/secret.rs` (take back, erase); this tick's lend cutoff | NOTHING: no sandbox port |
| `schedule.notice_firing_refused` | Schedule: `refuse` | NOTHING: no notice form for it |
| `run.ask_stop` | Run: `cancel`, `revoke`, `stand_down` of a running try | NOTHING: no port to the worker |
| `gate.intent_open` | G7-effect: `journal` | step 2: `effect::work`, once |

Named `WORK_` but not markers: `secret.custody_work_request` and `secret.custody_work_result` (kinds of signed act),
`line.work_has_a_held_hold` (a refusal word).

| Due job | Declared by | Armed by | Run in this tick by |
|---|---|---|---|
| `checkin.rung_wait`, `checkin.cutoff`, `checkin.window` | Check-in `jobs()` | Check-in `open` and a climb | core move: `ask_of_due`, `on_due` |
| `replica.retry_exchange` | Replica `path::jobs()` | Replica `retry_exchange` (`arm_retry`) | core move: `units_for` sent through `ports.path` |
| a pack's jobs | the pack's declaration | `arm_jobs_in_force` at install and open (G6) | `call::run`, `Origin::Job` |
| People's way back by sign-in (`WayBackStart::due`) | NOBODY (People cannot name `JobDecl`) | nothing | never: `land_way_back` never runs |
| an invitation's end (`Invitation::ends_at`) | NOBODY | nothing | never: `run_out` never runs |
| Memory's erase sweep | NOBODY (memory-7) | nothing | never |

Grant's lapse, Run's leases and a lend's cutoff are steps of the tick, not jobs.

## Open questions and choices marked

`CHOICE[C12]` (due.rs: every firing claims a Run), `CHOICE[C35]` (due.rs: a revoked firing refuses the row), `CHOICE[C36]`
(markers.rs: the purge retried), `CHOICE[C46]` and `CHOICE[C58]` (the unjoined copy), `CHOICE[C48]` (tick.rs: only the Gate
starts work), `CHOICE[C60]` (waits.rs: at least once or a gap). No OPEN id is touched. TRIAL ids gate-g7-tick-1 to 19.

## Invariants not tested here

- **GA-4** (a held act admitted at most once): `call.rs`'s; the tick only relies on it (tick-4).
- **SC-7's refuse branch** (the armer's Grant gone: revoked, then `refuse`): needs a Grant in the folded part, which only Grant's
  fold makes; the path is built, not tested.
- **Line's settle, Grant's lapse, a lend's cutoff** (step 6): need a line with this machine as issuer in `MachinePart`, a rooted
  vault with this machine's key, and custody rows. Built, not tested.
- **RN-1 across a crash between the commits of a firing**: the Gate has no crash points; see trial point 4.
- **The store's upkeep**: the Store's own tests; here only that it runs without a refusal.
- **GA-5, GA-9**: G7-effect's.

## Lifted

Nothing. The engine's `housekeeping(budget)` is ARCH-0086's shape; the steps are the design's.

## For the lead

- Join `tick::words::words()` (4 words) into `crate::words::words()` and `tick::PURPOSE_TICK` into the core's purposes.
- G6 (`call`): under `Origin::Job` take the job's body by its name (`CompiledBody::call`), judge under the pack's own Grant or
  the armer's (the work row's `started_under`), and read `Presented::OneMachine` as "no person" (tick-8); keep the held act's
  row at `RowKey::by_id(gate.held, HeldId)` or tell the tick (tick-9); `resume_held` and `drop_held` must answer
  `gate.held_act_gone` for an act admitted already, so that a marker left by a crash goes (tick-4).
- G6 (`open`): `rebuild_tables` through `commit::set_kinds` (the tick's reader then resyncs); `after_restart` at open (RN-9);
  `Gate.boot` from the randomness handed in; `signing_key` set, or no Grant ever lapses (the report says `gate.no_key_here`).
- G7-effect: `effect::work` clears `gate.intent_open` itself. G7-receive: the Replica retry job sends `units_for(peer)`.
- Decide trial point 4: declare the core's jobs "may be taken again", or accept that a crash loses a rung's climb and stops a
  repeating job.
- Declare jobs for People's way back and an invitation's end (on People's behalf, as `tables.rs` does for keys) and for
  Memory's sweep; give a port for a lend's clean-up, a way to stop a worker, a notice for Schedule's refused firing.
- Settings to declare: the lease of a try (tick-6), the compaction threshold in bytes (tick-14).
- One of Replica's `may_run(Claim)` and Schedule's/Run's per-row rule must go (tick-16).
- Left to build: disarming the jobs of a removed or switched-off pack at the rebuild (needs the packs' states; `jobs_for_schedule`
  leaves out a pack whose body is not here, which is not "removed"); the erase's carry (Replica's flow above); `renew_executor`
  for parked work of this machine; `cancel` again for cancelled work with an open try here; the try that a wake makes running
  is continued by nobody (no resume verb is declared; its holder is a worker the core does not drive).
- No outside crate added.

## Size

Code 1,502 lines (`tick.rs` 261, `due.rs` 396, `markers.rs` 451, `waits.rs` 153, `settle.rs` 155, `upkeep.rs` 86, comments
included); tests 707 lines (`tick/tests.rs`, 19 tests). Last `nice -n 10 cargo check -p core-gate` after a touch of `tick.rs`:
2.5 s; last `nice -n 10 cargo test -p core-gate`: 5.6 s, 157 tests of the crate pass (19 of them this module's), 1 ignored.

## The third round: the tick and the effects (Tue 1 Dec 2026)

Three numbers at the end of the run: `cargo check -p core-gate` after a warm one-line edit 0.46 s | `cargo test -p core-gate` 14.26 s | 24,731 lines of Rust in the crate, tests in.

What changed, by card:

- Card T21: the call of a commit of the tick's own work (`tick::core_call`) is the work, its subject and the moment on the commit's stamp. It counts no commits of the Store, and it does not use a marker's token, which the Store makes from its commit number.
- Card T24: the tick settles a hold with People's `settle_hold` only on the machine the hold names (`people_jobs::way_back_landing`); the end, the enrolment and each removal are acts of their own, signed as one chain by the key of this machine's own profile (`settle::machine_acts`) and folded in one commit.
- Card T12: the intent freezes the sending pack and the entry that hears its outcome (`effect::rows::ToldTo`); the outcome's commit owes it as work in Run (`core_run::owe_outcome`); the tick tells it behind a try of that work and the fence check (`markers::tell_outcome`), and ends it with a receipt when the pack was removed or a holder lets it go (`markers::end_owed_outcome`). `CompiledBody::settle` left the pack contract.
- VA4: the tick asks the vault's end row before any step (`core_vault::end::serves`).
- Run: a wait is woken by the commit number of its own row (`core_run::waking_by_commit`); a hold that is settled or given back takes its tries out of Run's index in the same commit (`core_run::settled_in`).
- Grant: the recheck of open work reads why a Grant ended (`GrantPart::end_of`): taken back, given up or reached by another end closes the work; run out by time does not.
- Replica: arming and claiming a home-only job ask one decision, `due::home_work_here` (RP-9).

Points, one line each (`id | kind | weight | one line`):

join-T12-one-commit | CONTRACT-GAP | heavy | The card joins the entry's batch and the end of the owed try in one commit; `call::run_clearing` takes marks to clear and no batch, so the tick lands Run's `outcome_delivered` in the commit after the entry's. A stop between the two leaves the outcome owed and the entry answers the next try by its kept call.
join-T12-freeze-at-bind | CONTRACT-GAP | medium | RESOLVED in the mail wave: frozen at the bind, in `call` (`effect::JournalFacts::told`). Was: Who hears an outcome is frozen at the first move of `effect::work`, before any send, not at the bind: `journal` is handed no table of verbs.
join-T12-let-go | CONTRACT-GAP | medium | The end "a holder let it go" is a move with no verb: `tick::end_owed_outcome` with `OUTCOME_LET_GO`.
join-T12-pack-grant | CROSS-NOTION | medium | Run's record of the owed work names no Grant; the entry's own call judges the pack's Grant. A take-back therefore refuses the telling and does not end the owed work.
join-T12-refused | SILENT | heavy | An entry that refuses ends its try failed, and Run gives the core no next try of it: the outcome stays owed until a person asks again, the pack is removed or a holder lets it go. No verb asks again yet.
join-T12-held | SILENT | medium | An entry held for an ask leaves its try running; after its lease Run takes the work again and the entry is called again while the first act waits.
join-T24-cancel-early | ORDER | medium | The tick settles a hold at the due row of its end, where a held request to cancel gives the end "cancelled". Nothing settles it at the moment a request is folded on the settling machine, and a wait of nothing is not settled in the commit that opens the hold.
va4-kept-time | ORDER | light | The check of the end row stops every step in a deleted vault. The job that ends a deleted vault's kept time does not exist yet; when it does, the check lets that one job through.
t21-same-moment | TYPE-GAP | light | Two commits of one work about one subject at one moment share a call; their receipts differ by their number among the receipts of that call.
form-intent | TYPE-GAP | medium | The intent's row is positional: its new last field makes an intent written before it unreadable. A positional form has no optional tail.
grant-ran-out | SILENT | light | The side "a Grant that ran out by time closes no open work" has no test; the take-back side is held by the joined tests.
home-work-frozen | SILENT | light | The frozen case of a hand-over of the home has no test at the tick; with no hand-over row the decision reads as before.

Where a meter would hang (not built): `markers::tell_outcome` (outcomes owed read per tick; commits per delivery, two before the entry and one after; deliveries refused at the fence check; outcomes that wait after a refused telling); `tick::run_steps` (one read of the end row per tick); `due::home_work_here` (hand-over rows read per arming and per firing of a home-only job); `effect::step::record` (owed work made per outcome; index entries taken out per settlement).

Direct decodes of a stored row in these files, unchanged by this run: 5 places (`tick/deposits.rs` 1, `tick/due.rs` 1, `tick/markers.rs` 1, `effect/rows.rs` 2).

## The fourth round: the way back in, the fold and the tick (Tue 1 Dec 2026)

Files: `core-gate-read/src/fold.rs`; `core-gate/src/tick/{due,markers,settle,waits,joined,tests_round3}.rs`,
`src/effect/tests.rs`, `src/walk/item_02_people_and_grants.rs`. The numbers are at the end of this part.

Built:
- Card T24, end to end. The fold hands People the machine at the vault's root as the act knew it (`root_machine_at`: the
  machine the rooting commit names, while it stood for the act); a hold that names any other machine counts for nothing.
  A landing is one commit of the settling machine's own key: the end of the hold, then the enrolment and each removal,
  every one naming that end among its parents (`settle::machine_acts`).
- The fold hands Grant the holder of the vault's root (`fold_act_proved_rooted`), and Machine the vault's switch for
  removing the last full copy.
- A job that waits on a held inner act is checked BEFORE its body runs again (`waits::firing_stopped`): revoked try, the
  armer's Grant taken back, or a try that is no longer this machine's open one. Its waiting row and the key of its call
  leave with the marker (`markers::drop_waiting`).
- ONE answer to "is this machine the home in force" (`due::home_in_force`), for arming a job wanted once, for claiming it
  and for Run's owed outcomes: with no home picked, the machine that made the vault (card T13).
- The fold's tests: the reference is compared once for each set of acts, not once for each arrival order.

Notes, in the fixed form:
- g4w-1 | CROSS-NOTION | heavy | In start A the key of the Owner's first device is the vault's root; Vault refuses its removal (`vault.root_stays`), so a way back in cannot remove a lost ROOT device. The walk loses a second, enrolled device. A hand-over of the root by the kit (VA-6) is walked nowhere.
- g4w-2 | CONTRACT-GAP | medium | `TRIAL[join-T24-root-handed-on]`: after a hand-over of the root the card has the new root's machine settle a hold; no part names that machine.
- g4w-3 | CROSS-NOTION | medium | `TRIAL[join-T13-run-is-home]`: Run's `is_home` reads the pick alone. The tick decides with `home_in_force` and hands Run a job wanted once as one this machine may run, until Run reads Machine's `effective_home`.
- g4w-4 | CROSS-NOTION | medium | `TRIAL[join-T26-frozen-home]`: Replica's `home_work_allowed` takes "is the home" from the pick alone, so a hand-over begun by the machine that made the vault before any pick is not read.
- g4w-5 | CONTRACT-GAP | medium | `TRIAL[join-waiting-drop]`: the call door has no drop for a waiting act; the tick deletes the waiting row and the key of its call, and the dropped act has no receipt of its own.
- g4w-6 | CROSS-NOTION | medium | `TRIAL[join-machine-full-copies]`: Replica's proof of the full copies at an act's parents and Setting's verdict on `machine.home_pick` for the signer are not handed to Machine's fold yet.
- g4w-7 | FAULT | heavy | The seconds of the fold's tests are the signature checks of an unoptimized test build (6 to 10 ms for each folded act), not the reference and not the length of the logs. With the dependencies compiled at `opt-level = 3` in the test profile the same 48 tests take 0.23 s.

Old-fix properties (the ids of briefs 20 and 22 that are about the fold, the tick and the effects):
- GA5, GA7, GA9, GA19: held by the tests of `effect/tests.rs` that name them in their doc comments.
- GA17: held by `tick::joined::a_revoke_of_a_parked_firing_drops_its_held_act_and_a_later_go_is_refused` and `a_job_that_waits_on_a_held_inner_act_does_not_run_again_once_its_armers_grant_was_taken_back`.
- GA18, GA28, GA29, GA31: named or argued in the fifth round, below.

## The fifth round: one home, Run's fence, the revoked end, the settler (Tue 1 Dec 2026)

Each line: `id | kind | weight | one line`. The files of this round: `tick.rs` and `tick/` (not `joined.rs`, not `tests.rs`), `effect.rs`, `effect/`, the fold of `core-gate-read`, `core-run`, `core-gate-bodies`, and the walk's `item_02_people_and_grants.rs`.

- g5t-1 | CROSS-NOTION | medium | Card T13, one answer to "is this the home": Run's `is_home` reads Machine's `effective_home` (the pick; with no pick the machine that made the vault while it is in), and the tick hands Run a job as it is declared. `TRIAL[join-T13-run-is-home]` is resolved. Left: the tick also reads Replica's hand-over of the home (`TRIAL[join-T26-frozen-home]`), which Run's public `may_claim` does not; the cure is `may_claim` taking `core_run::Home`, as `deliver_outcome` does.
- g5t-2 | CROSS-NOTION | medium | The fence of a waiting job is Run's own: `core_run::latest_try_stands` is RN-3's `fence_stands` for the latest try of a work, which may be parked. The tick's hand copy checked the try's state and machine only; Run's also compares the work's executor and fence number with the try's.
- g5t-3 | CROSS-NOTION | medium | After a take-back a waiting job's try is closed as REVOKED by Run's `grant_rechecked` (`tick/waits.rs`, `revoke_firing`), the same path as the recheck of every open try; any other stop still ends it failed with Run's word.
- g5t-4 | CROSS-NOTION | medium | Card T24: the body of `people.start_way_back` names the machine at the vault's root as the hold's settler on whichever machine the start is made (People's fold counts no other), and refuses `people.hold_names_no_settler` after People's own refusals when the vault names none.
- g5t-5 | CROSS-NOTION | heavy | Card T2: a proved end of People that its own rule refuses in the state folded so far (its signer was removed by an end of the same moment) is folded by People's `fold_proved_end`, which writes the roster's key state, the binding, the recovery root, the person's standing and the end's act. `TRIAL[join-t2-people-end]` is resolved. A proved human binding writes nothing on this path, as before.
- g5t-6 | CROSS-NOTION | heavy | A lost ROOT device is walked by one ignored test (`walk::item_02_people_and_grants::item_2_the_owner_whose_only_device_holds_the_root_is_brought_back_in_after_losing_it`): Vault refuses the removal of the root's key (`vault.root_stays`), and no door hands the root over (VA-6).
- g5t-7 | DOCS-DIFFER | light | `fold::tests::a_standing_grant_row_that_a_late_take_back_reaches_is_deleted_when_the_log_is_folded_again` keeps the baseline's name. In both orders of the two ids the row is rewritten as ended and no key is deleted; the test asserts that the standing row written before the take-back arrived is gone from the store.
- g5t-8 | CROSS-NOTION | medium | Card T27: the tick's `secret.retire_keys` step calls Secret's `resume_retires`, so the old key of a rotation and the keys of a take-back are retired after a stop, and their marker drains (`resume_erases` acted on an erased record only). No test walks a rotation through the tick yet.
- g5t-9 | FAULT | medium | VA4: `Gate::owes_work` says no in a vault that serves no more, as the tick runs no step there; a host that follows it no longer ticks in a loop over a marker that never drains.

Old-fix properties, the fifth round (the ids as briefs 20 and 22 write them):
- GA28: `effect::tests::a_route_that_may_not_carry_a_row_the_act_was_served_refuses_before_the_send` and `a_secret_named_under_a_binding_that_is_not_the_values_is_refused_before_the_send`.
- GA29: `effect::tests::rn_13_an_intent_whose_work_another_machine_executes_is_not_sent_here` (the try ended here: nothing is sent, the intent stays as written) and `leave_it_closes_the_intent_as_not_confirmed_and_the_hold_stays_held` (an unknown delivery stays unknown). Its half "a send stops when its authority ends" has no test among the effects' tests.
- GA31: held by the types, no test. A send ends in one closed type (`effect::SendOutcome`: sent, failed, unknown) and a look-up in another (`effect::LookUp`: sent, not there, cannot tell); `effect/step.rs` matches each with one arm for each variant and no catch-all, so a new outcome does not compile until every route handles it.
- GA18: held by `tick::tests::the_budget_stops_the_tick_and_says_more` (work the budget leaves is not refused; it stays owed and the report says more) and `tick::tests::an_ask_that_still_waits_keeps_its_marker_and_calls_nothing` (nothing is spent while an ask waits). "Charges" fell away at the tick: the tick charges nothing; money is held by the paid act's own hold at the call.
- GA26: not held by a test of the tick. The walk's `item_5_after_an_erase_no_kept_answer_of_a_read_holds_the_erased_words` holds the half about kept answers; what a receipt keeps of an erased subject is the commit door's.

