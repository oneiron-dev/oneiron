# core-gate, J2: the join of `tick`

Builder: Claude Opus 5.5, wave 5, Sun 29 Nov 2026. Copy: `build/w5/j2-tick/core`. Files changed: `src/tick.rs` and
`src/tick/{due,markers,settle,upkeep,waits,tests}.rs`; new: `src/tick/{erase,owed,people_jobs,joined}.rs`. Nothing else in the
copy was changed. Read: the three architecture files, NOTES-G7-TICK, -G6-CALL, -G7-EFFECT, -G6-OPEN, -G7-RECEIVE, Replica's
"Second pass", step 3 parts 1.5, 1.12, 1.14, choice C12, and the lower crates' functions called.

## Built

- **The three failing tests are joined tests now** (`tick/joined.rs`), on vaults made by `Gate::open`:
  - `a_held_act_answered_with_a_go_is_applied_by_one_tick_and_a_second_tick_does_nothing`: start C, Bob invited and admitted
    through `people.invite` and `people.accept`, rooted by `Gate::root(Start::OwnersKey)` (start A), Bob's key enrolled by the
    Owner through `people.enrol_key`, his Grant (no role) given through `grant.give`. Bob calls `memory.put_record` through
    `Gate::call` (proved by his key): held ("always ask": since 22 Dec 2026 by the Owner's own row about Bob's reversible work;
    before, "no role, no mode in force" was enough). The Owner answers through `checkin.answer`
    (on the rung, not the asker). ONE tick: `effect::route_settled` first (not an intent's ask), then `call::resume_held`; the
    record lands with its receipt in one commit, the held row is gone, the ask is spent, the marker cleared. A second tick
    drains nothing and lands no act.
  - `a_held_act_answered_with_a_deny_is_dropped_by_one_tick_with_a_receipt_and_nothing_of_it`: `call::drop_held`, a receipt
    "dropped" with `gate.ask_denied`, nothing of the act written.
  - `a_pack_installed_through_pack_install_is_in_the_table_of_verbs_after_the_tick_drains_its_marker`: `pack.install` through
    `Gate::call`; one tick, `open::rebuild_tables` once for every marker, the pack's verb is `VerbBody::Pack`, and the same
    commit arms the pack's job (below).
- **`checkin.settled`**: `effect::route_settled` first for every marker (an intent's ask is settled there, its marker cleared in
  that commit; one that still waits keeps it), then `resume_held` / `drop_held` as before.
- **Work owed that nobody drained** (`tick/erase.rs`, `tick/owed.rs`, `tick/people_jobs.rs`): every marker of the workspace now
  has a drain (table below). The erase: `memory.erase.carry` by Replica's `who_else_holds` and `carry_erase` (the carrier's
  record, marks sent through the path port to every machine that has not confirmed), then, once this machine has swept, Memory's
  case folded one confirmation per commit (`next_memory_confirmation`), the marker cleared when Replica's record is complete and
  Memory says "complete in the vault"; `memory.erase.sweep` by a one-time due row of the core job `memory.erase_sweep`, taken as
  a Run (step 3, 1.5: "the core, at `tick` (a Schedule row, taken as a Run)"), whose move compacts the Store's log, then lands
  `sweep_done`, this machine's `confirm_here` and the marker's clear in one commit. `run.ask_stop`: `stop_confirmed` for a
  stopping try of this process. `schedule.notice_firing_refused`: one line of the report. `secret.lend_cleanup`: cleared when no
  clean-up is owed. People's two deadlines and Memory's sweep run from the table of core jobs by the due row's job name.
- **The table of core jobs** (`due::CORE_JOBS`): each entry names its move, "may be taken again", and the declaration the core's
  declaration lacks. `due::jobs_here` lays it over the tables' jobs (`tables::jobs_for_schedule`), so Run's claim of a core job
  carries "may be taken again" on its work row. A core move answers a `CoreMove` (rows, signed acts, markers to clear).
- **The crash cases** (step 4): all seven core jobs "may be taken again"; one act per occurrence; a core move's commit carries
  the firing's call key; Run's `after_restart` at the first tick after an `open`. Five tests on a folder store opened again with
  `Gate::open` after the Gate was dropped between two commits (`tick::tick_until`: the tick dies after the firing's commit
  `claim`, `start` or `act`).
- **A due pack job end to end** (step 3; `call::run` takes `Origin::Job` in this copy, so the test is not ignored): armed at the
  rebuild the install owes, claimed, started, fired through `call::run(.., Origin::Job { .. }, ..)` as the pack under its own
  Grant, ended, answered, next due 1,400; then five periods missed (1,400 to 1,800): it runs once at 1,850, next due 1,900.
- **Intents** (step 5): `effect::work` once per tick (unchanged); a joined test with a port scripted in `Ports::outside`
  (`an_intents_unknown_send_asks_the_owner_and_the_go_routed_at_tick_sends_it_once_more_under_the_same_id`): a pack's body calls
  `call_port`; the act's commit journals the intent; one tick sends it once, the outcome is unknown, the look-up cannot tell,
  the Owner is asked once; his go through `checkin.answer` is routed by `effect::route_settled` at the next tick, and the send
  goes once more under the same id, its outcome recorded.
- **`Gate::owes_work()`** (pub, `tick/upkeep.rs`): true when a marker is owed that the next tick drains at once; `next_wake` is
  now when it is true at the end of a tick.
- **The feed reader** drops a wake whose signal landed before the commit that parked the try (gate-j2-15).
- **Tests: 34 of `tick::` pass, 1 ignored** (20 in `tests.rs`, 15 in `joined.rs`; the ignored one, in `joined.rs`, has its full assertion). Every
  tick test builds its vault with `Gate::open`; the step tests of `tests.rs` lay the test's kinds and jobs beside the core's after
  the first tick (no pack may declare under `gate.`). The crate: 221 pass, 3 ignored, 8 fail, all `receive::tests` (the same
  eight as before this module's changes; none calls `tick`). No warning.

## Every marker and job, with the last column filled

| Marker | Written by | Drained by (J2) | What is left |
|---|---|---|---|
| `checkin.settled` | Check-in: `answer`, `on_due`, `withdraw`, a replacing `open` | markers: `effect::route_settled`, else `resume_held` (go) / `drop_held`; cleared after (tick-4) | the clear is its own commit (tick-4) |
| `checkin.notice` | Check-in: `open`, a climb | markers: `notice` to the notifier; no notifier: cleared | one commit per ask with no notifier |
| `vault.retry_held` | Vault | markers: `fold::retry_held`, one commit | - |
| `memory.index.vector` | Memory | markers: `vector_fill` via the embedder | stays with no embedder (by design) |
| `memory.index.owed`, `replica.index_arrival`, `replica.index_owed` | Memory, Replica | markers: `index_arrived` | - |
| `replica.made_current` | Replica copies | step 1: copy state read again | - |
| `memory.erase.purge` | Memory: `erase_begin` | markers: `core_memory::purge` | - |
| `memory.erase.carry` | Memory: `purge` | markers (J2): `carry_erase`, marks sent, confirmations folded, cleared when complete in the vault | waits for every other machine; sent again each tick (j2-2, j2-4) |
| `memory.erase.sweep` | Memory: `purge` | markers (J2) arm `memory.erase_sweep`; the due step runs it and clears the marker | - |
| `pack.rebuild_verb_table` | Pack | markers: `open::rebuild_tables` once; the jobs in force armed in the clear's commit (J2) | `call` rebuilds too (double work) |
| `secret.lend_cleanup` | `core_body/secret.rs`; the lend cutoff | markers (J2): cleared when nothing is owed | a clean-up owed stays: no port (j2-7) |
| `schedule.notice_firing_refused` | Schedule: `refuse` | markers (J2): one line `gate.firing_refused` in the report | no notice form (j2-9) |
| `run.ask_stop` | Run: `cancel`, `revoke`, `stand_down` | markers (J2): `stop_confirmed` for a stopping try of this process; cleared | a worker outside the core (j2-8) |
| `gate.intent_open` | G7-effect: `journal` | markers: `effect::work`, once | an intent whose ask is open stays (effect's) |

| Due job | Declared by | Armed by | Run by | May be taken again |
|---|---|---|---|---|
| `checkin.rung_wait`, `checkin.cutoff`, `checkin.window` | Check-in `jobs()` | Check-in `open`, a climb | core move `checkin_on_due` (no ask waiting on the row: done) | yes, by the tick's table (j2-1) |
| `replica.retry_exchange` | Replica `path::jobs()` | Replica `arm_retry` | core move: `units_for` through `ports.path` | yes, by the tick's table (j2-1) |
| `memory.erase_sweep` | the tick's table (for `tables.rs`) | the tick, at `memory.erase.sweep` | core move `erase::sweep` | yes |
| `people.invitation_end` | the tick's table (for `tables.rs`) | the tick's step "arm" (j2-10) | core move: `run_out` | yes |
| `people.way_back_landing` | the tick's table (for `tables.rs`) | NOBODY: `people.start_way_back` must arm it | core move: `land_way_back`, signed by this machine's key | yes |
| a pack's jobs | the pack's declaration | `arm_jobs_in_force` at a later `open`, and (J2) at the rebuild an install owes | `call::run`, `Origin::Job` | as the pack declares |

### The `JobDecl`s the core's declaration must gain (for the owner of `tables.rs`)

| Name | Cadence | Late rule | Other |
|---|---|---|---|
| `memory.erase_sweep` | `When::Deadline` (armed about one erase, due at once) | `Late::Run` | every machine that erased; may be taken again |
| `people.invitation_end` | `When::Deadline` (at `Invitation::ends_at`, recording clock) | `Late::Run` | may be taken again |
| `people.way_back_landing` | `When::Deadline` (at the start's `due`) | `Late::Run` | wakes a stopped vault; may be taken again |

And "may be taken again" on the four jobs Check-in and Replica declare (`JobDecl::new` today). Until then the tick's table lays it
over them; once the declarations carry it, the `declare` fields of `CORE_JOBS` go and its `taken_again` flags change nothing.

## Not built as designed: the join faults (`rg 'TRIAL\[gate-j2'`)

- **gate-j2-1** (due.rs). The core's own jobs are declared "not taken again" in Check-in's and Replica's crates, and a crash
  between a firing's claim and its end loses a rung's wait or stops a job. Step 3, 1.14 lets a kind declare it "when it does
  nothing outside the vault"; C12 requires it for a job wanted once. Built: the tick's table lays it over every core job.
- **gate-j2-2** (erase.rs). No port says which machines can be reached (`who_else_holds`'s `reachable`): every other machine is
  "unknown" and must confirm (ME-6 counts an unreachable machine as unknown); a send that fails is reported.
- **gate-j2-3** (erase.rs). No notion keeps the count of saved copies the statement and the carrier's record need: 0.
- **gate-j2-4** (erase.rs). Replica gives the erase's marks and no rule for sending them again; its retry job sends
  `units_for(peer)`, not the marks. Built: sent again at every tick while the marker stays.
- **gate-j2-5** (erase.rs). No notion names "the old carriers" of an erase on one machine (step 3, 1.5: "the list of old
  carriers still to sweep"; Memory's case holds none). Built: the Store's log, compacted at the sweep whatever its size.
- **gate-j2-6** (markers.rs). An install's commit arms no job and `open` arms the jobs in force only at a later open, so a pack's
  job would not run until the vault is opened again. Built: the rebuild the install owes arms them in its clear's commit.
- **gate-j2-7, CLOSED in the mail wave** (owed.rs). An ended lend's clean-up is seen done through the host's sandbox port
  (Secret's `cleanup_seen_by`), asked once per tick after the budget for it is taken; on a host that fills no sandbox the
  marker stays.
- **gate-j2-8** (owed.rs). Run asks a running try's holder to stop and no port reaches a worker. Built: the tick stands for every
  holder of this process, which runs nothing between two entries of the Gate (`stop_confirmed`); a worker outside the core (an
  organ, a model session) needs that port.
- **gate-j2-9** (owed.rs). The notifier takes only Check-in's `Notice` (it names an ask): a refused firing has no notice form.
  Built: one line `gate.firing_refused` in `TickReport.refused`, naming the job and the armer.
- **gate-j2-10** (people_jobs.rs). `people.invite`'s commit arms no due row for the invitation's end, though `Invitation` says
  "The Gate writes a due row". Built: the tick's step "arm" arms one for every open invitation that has none (a scan of the
  table of invitations at every tick). The way back's due row cannot be armed this way (People's part lists no waits).
- **gate-j2-11** (waits.rs). `open` does not call Run's `after_restart` (G6-open's notes asked it). Built: the lapsed step calls it
  at every tick (one commit per try of an earlier process), leaving the Run kind `gate.send` to G7-effect.
- **gate-j2-12** (joined.rs). The core's test run of a pack that carries code is not a verb: a compiled pack installed through
  `pack.install` stays a candidate for good. The tests write its verdict with `core_pack::record_verdict` in a commit of the host.
- **gate-j2-13** (joined.rs). The install gives the pack no Grant (`grant_asked` is given by nobody): its job is armed, fires,
  and is refused `grant.missing_power` at every occurrence until the Owner gives the Grant through `grant.give`.
- **gate-j2-14** (joined.rs). A pack's act is always asked when no mode row says otherwise: a pack is no person, has no role, and
  "no default" is "always ask". So a due pack job is held: its try parks on the held row; the Owner's go resumes the act at the
  next tick and the try wakes running; then nobody ends it (no verb continues a woken try, and the tick runs only firings it
  claims). The due row stays started and the job never fires again (test `a_due_jobs_act_that_must_ask_...`). The resume knows
  `Origin::Job { work }`: `call::resume_held` (or the tick after it) should end the job's try with the act's end. The end-to-end
  test gives the pack a vault policy row "never ask" through `checkin.write_mode_row`.
- **gate-j2-15** (waits.rs). Run's `waking` matches each feed entry against the waits as they stand now, so the commit that wrote
  the held row, which landed in the same tick before the try parked on it, woke the try at once. Built: the tick drops a wake
  whose signal is not later than the commit that parked the try. Run's `waking` should compare commits itself.
- **gate-j2-16** (due.rs). The first builder made a firing's act from the work and its count of failures, so the next try after a
  crash was another act and ran its effect again. Built: one act per occurrence. A pack's job is then a repeat of the same call
  after a crash (GA-3: the first answer, no second effect; a refusal is not kept, so a failed act runs again), and a core move's
  commit carries the act's call key, so a firing that finds it ends done without running the move twice. "May be taken again"
  becomes exactly once for whatever lands inside the Store. Cost: one key-of-the-call row per firing whose move writes; no rule
  removes kept calls (GA-3 keeps them all), so a job that fires every minute adds 1,440 rows a day.
- **gate-j2-17** (joined.rs). No verb writes a try off (Run's `write_off` has no verb), so a job not taken again whose try became
  unconfirmed in a crash after "started" never fires again: Run answers `Wait` for ever (test
  `a_crash_after_the_start_of_a_repeating_job_not_taken_again_stops_the_job_for_good`).
- **gate-j2-18** (upkeep.rs). `tick` is the host's clock, and the host has no way to learn that a call owed work at once:
  `next_wake` was computed before the call and names due rows only. An answer given between two ticks would resume its act only
  at the next due row (the rung's wait: a day later). Built: `Gate::owes_work()`.
- **Kept from G7-tick, still standing**: tick-1 (one clock), tick-2 (the core's upkeep's place and origin), tick-3, tick-4 (the
  settled marker's clear is a commit of its own), tick-5 (the writer class `Outside`), tick-6, tick-7, tick-8, tick-10 to tick-18.
  **Closed**: tick-9 (`call::held_key` is `by_id(gate.held, HeldId)`: used), tick-19 (by j2-1), the five markers nobody drained.
- **Met again, other modules'**: gate-g7r-15, the commit door refuses the first commit of `memory.erase` (`gate.writer_mismatch`,
  the emptied body does not read as Memory's): the fully joined erase test is ignored with its whole assertion; the passing one
  lands that commit as the receive tests do (the batch stamped and handed to the door as ops). gate-g7r-4: "the keys of what was
  erased retired" has no carrier on the asking machine either (Memory's purge asks no retire, Secret's retire is private).

## The trial points, plainly

1. **Commits for one ordinary act that asks, from call to done** (printed by the joined test): **6**. The call that holds it (the
   held row, the ask, the rung's due row, the notice owed, the receipt "held"): 1. The Owner's answer: 1. The tick: 4, which are
   the resumed act (its rows, the spent answer, the held row deleted, its receipt), the settled marker's clear, the notice
   marker's clear (no notifier), and the feed reader's acknowledgement. Without the bookkeeping: 3 (hold, answer, act).
2. **One due job's firing**: **5 commits** and 5 receipts under the job's name: claim (Schedule's start and Run's claim), Run's
   start, the act (`call::run`), Run's end, Schedule's answer (next due time). The tick that fired it wrote 7 (with the rebuild
   that armed it and the feed's acknowledgement).
3. **The erase after its first commit, on one machine**: 12 commits in 3 ticks: purge 1, the carrier's record 1, the sweep's due
   row 1, the sweep's firing 5 (its move: compaction, `sweep_done`, `confirm_here`, the marker's clear), the feed 1; next tick:
   Memory's case folded 1, the carry marker cleared 1, the feed 1; the third is quiet.
4. **Markers that still nobody drains to the end**: `secret.lend_cleanup` while a clean-up is owed (no port, j2-7);
   `memory.erase.carry` while another machine has not confirmed (it waits, sends again each tick, j2-2, j2-4); an intent whose
   ask is open (effect's). People's way back: its job and move are built, nobody arms its due row.
5. **What a host must do so that a held act ever resumes.** It resumes only at `tick`. A host calls `tick` (a) after every `call`
   when `owes_work()` says so (an answer owes `checkin.settled`), (b) at `TickReport::next_wake`, (c) at once when the report says
   `more`. `next_wake` now covers: Schedule's `next_wake` (rows that wake a stopped vault); the next due row of every job that may
   run here (the tick's own core jobs included: a rung's wait, a cutoff, a window, a sweep, an invitation's end); the next lease
   end of this machine's tries; the next lend cutoff; the next end of a Grant; and now when work is owed at the end of the tick
   (a firing's ask that settled, a notice). The design must say who calls `tick` and when: today only the host's own loop does, and
   a host that sleeps until `next_wake` must also wake after its own calls.

## What the design must decide (the crash cases)

- Whether the core's own jobs are "may be taken again" (recommended, built as the tick's overlay; tested both ways: with it a
  crash after the claim of a rung's wait loses nothing, the try lapses at the first tick after `open`, the Schedule backs off,
  the second try moves the ask; without it the one-time row is removed and the ask never climbs). Where it is declared:
  Check-in's and Replica's `jobs()` and `tables.rs`.
- That a firing is ONE act per occurrence, whatever the try (Run's `fired_again` sets the try's act to "this firing's"): with it,
  "taken again" is exactly once for what lands inside the Store (tested: a crash after the act runs its move once).
- What ends an unconfirmed try of a job not taken again: a verb for Run's `write_off` (the Owner's), or an ask that Run opens.
  Without one, a crash after "started" stops a repeating pack job for good (tested).
- Whether the tick may treat every holder of its own process as stopped between two entries (j2-8), and who drives a try that a
  wake makes running (j2-14).

## What the owners of the other modules must do

- **`tables.rs`**: the three `JobDecl`s above; join `tick::words::words()` (5 words: `gate.no_core_move`,
  `gate.marker_unreadable`, `gate.ask_denied`, `gate.setting_unreadable`, `gate.firing_refused`) and `tick::PURPOSE_TICK`.
- **Check-in, Replica** (their `jobs()`): `.may_be_taken_again()` on their four jobs.
- **`commit/check.rs`**: let an emptied body of `memory.record` through when the row's mark says the erase has begun
  (gate-g7r-15); then remove the `#[ignore]` of `an_erase_asked_through_memory_erase_is_complete_in_the_vault_...`.
- **`call.rs`**: a marker argument on `resume_held` / `drop_held`, so `checkin.settled` clears in the act's commit (tick-4); end
  the job's try when the resumed act's origin is `Origin::Job` (j2-14); `after_commit` rebuilds the tables on a catalogue change
  and the tick rebuilds again for the marker: keep one (the tick's also arms the jobs).
- **`open.rs`**: call Run's `after_restart` (then the tick's call finds nothing); arm the jobs at the rebuild of an install if the
  tick's arming moves there.
- **`core_body`**: `people.invite` arms `people.invitation_end` in its commit (then the tick's step "arm" goes);
  `people.start_way_back` arms `people.way_back_landing` about the start act's id at its `due`; `pack.install` gives the pack the
  Grant it asks, or the Owner's ask for it opens; a verb for the core's test run's verdict; a verb for Run's `write_off`.
- **Run**: `waking` compares the entry's commit with the wait's (j2-15).
- **The lead (`types.rs`)**: a sandbox port for a lend's clean-up (j2-7), an answer of the path port about reachable peers (j2-2),
  a notice form for a refused firing (j2-9). Secret: a public retire for an erase's keys if any key is per row (gate-g7r-4).

## Open questions and choices marked

`CHOICE[C12]` (due.rs: the core's own jobs "may be taken again"; every firing claims a Run), `C35`, `C36`, `C46`, `C48`, `C58`,
`C60` unchanged. No OPEN id touched. TRIAL ids gate-j2-1 to gate-j2-18.

## Invariants not tested here

- People's way back landing: built, not run by a test. No way back can start in this build (`people.start_way_back`'s draft
  must be signed by the recovery root, verbs-b-10), and nobody arms its due row.
- GA-4 across a crash between a resumed act and its marker's clear: relied on (the next resume answers `gate.held_act_gone`).
- Line's late settle, Grant's lapse, a lend's cutoff: as G7-tick said (need a line, a Grant that ends, custody rows).

## Lifted

Nothing.

## Size

`tick.rs` 310 lines; `tick/due.rs` 581, `erase.rs` 211, `markers.rs` 500, `owed.rs` 124, `people_jobs.rs` 97, `settle.rs` 157,
`upkeep.rs` 134, `waits.rs` 215: 2,329 lines of code with comments. Tests: `tick/tests.rs` 782 and `tick/joined.rs` 923 lines,
35 tests (34 pass, 1 ignored). Last `nice -n 10 cargo check -p core-gate` after a touch of `tick.rs`: 4.9 s; last
`nice -n 10 cargo test -p core-gate tick::` after a touch: 8.5 s (the 35 tests in 0.95 s). No outside crate added.
