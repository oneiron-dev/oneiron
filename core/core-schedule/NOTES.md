# core-schedule: the builder's notes (notion 14, Schedule)

Three numbers now (the fan-out, the lapse of a row armed again under its marker; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-schedule`, on the builders' host, other builders on the machine): `cargo check -p core-schedule` after a warm one-line edit **0.22 s** (the workspace's 3.10 s) | `cargo test -p core-schedule` **0.81 s** (39 tests) | **2,910** lines of Rust. Under both budgets (10 s, 40,000 lines).

Three numbers before that (the fan-out: need TAG-N7; `RUNS=1 JOBS=5 tools/crate_seconds.sh core-schedule`, on the builders' host, other builders on the machine): `cargo check -p core-schedule` after a warm one-line edit **0.38 s** (the workspace's 3.69 s) | `cargo test -p core-schedule` **0.85 s** (38 tests) | **2,878** lines of Rust. Under both budgets (10 s, 40,000 lines). The point is in the part "The fan-out" at the end.

Need G2, a heard change reaches a body, with the mends of need G1 (the second core wave, Tue 1 Dec 2026). Three numbers now (`RUNS=3 JOBS=5 tools/crate_seconds.sh core-schedule`, on the builders' host, other builders on the machine): `cargo check -p core-schedule` after a warm one-line edit **0.15 s** | `cargo test -p core-schedule` **0.49 s** | **2,698** lines of Rust. Added: a job that hears is armed like a deadline (the core gives its moment), and its declaration is refused unless it runs on the home machine, at the vault's level, armed by the core alone.

Figures (core wave, fourth run, `JOBS=4 tools/crate_seconds.sh core-schedule`): check after a one-line edit 0.17 s
(the workspace 1.77 s); tests 0.54 s; 2,693 lines of Rust (1,784 without `src/tests.rs`, unchanged; 2,651 before this
run, 1,949 before the core wave).
Measured on the builders' host while other builds ran, not the measuring machine.

Where a stopwatch or counter of the engine will hang (built by none here): `due` (index entries read and items given per
tick); `next_wake` (index entries scanned per idle call); `rebase` (rows and index entries rewritten per restore);
`first_due_rows` and `arm_jobs_in_force` (rows armed per install and per `open`); `DueRow::from_row` (due-row bodies
decoded per tick); `zone_of` (zone look-ups per move, and refusals for a zone not known).

## Core wave, builder b15-schedule-4 (Tue 1 Dec 2026)

- A zone named in `KnownZones` with no offsets has no rules and is not known: every move that reads a wall time goes
  through `zone_of`, so arming refuses, `finish_with_zones`, `lapse_with_zones` and `rebase_with_zones` refuse with
  `schedule.zone_not_known` and write nothing, and the key's hook leaves the row as it is. Tested on an overdue row.
- `after_absence` hands back `Result`: a restored or overdue wall time whose zone is not known is refused, as `rebase`
  refuses it, instead of being read as due at its stored time.
- The tests that hold brief 15's old-fix properties name their ids; see "Old-fix properties".

## Core wave, builder b15-schedule-3 (Tue 1 Dec 2026)

Points, one per line (`id | kind | weight | one line`):

- zone-not-known | CONTRACT-GAP | medium | Resolved. A stored wall time whose zone has no rules here is refused by `finish`, `lapse` and `rebase` with `schedule.zone_not_known`; nothing is written, so the row is never read as the end of its series and never deleted. `rebase` refuses as a whole, so a restore with such a row waits for the zone's rules. Test: `wall_time::a_stored_wall_time_whose_zone_is_not_known_here_is_refused_unchanged_by_finish_lapse_and_rebase`.
- known-zones | TYPE-GAP | medium | Every move that computes a wall time's occurrence takes one value, `KnownZones` (a zone's name to its `ZoneOffsets`; a zone not in it is not known here): `arm_with_zones`, `arm_jobs_in_force_with_zones`, `first_due_rows_with_zones`, `arm_again_from_changed_key_with_zones` (the key's hook), `finish_with_zones`, `lapse_with_zones`, `rebase_with_zones`, and `after_absence`. One table, not one zone, because `rebase` and the key's hook move rows of many zones in one call. A row keeps its trigger, not its zone's offsets: a change of the zone's rules reaches its next occurrence.
- join-civil | CROSS-NOTION | medium | Narrowed: the moves under their old names hand in `NO_ZONE` (the table with no zone; `pub static`, the Gate's present argument). When the Gate looks zones up, its callers call the `_with_zones` moves; then the old names go and the new ones may take them.
- join-T16 | CROSS-NOTION | light | Resolved: every reader outside the crate calls `DueRow::from_row`, so `DueRow` is the one stored struct again (no newtype, no `Deref`, no open-tuple reader). The ids of the row and of its armer are written by `Id` itself (one binary of 33 bytes); the crate's own adapter for them is gone, and the row writes the same bytes as before (pinned in `a_due_row_is_stored_by_name_and_read_by_its_one_reader`).

## Core wave, builder b15-schedule-2 (Tue 1 Dec 2026)

Points, one per line (`id | kind | weight | one line`):

- seam-civil | TYPE-GAP | medium | Resolved: the seam has `Trigger::Civil { hour, minute, zone, days }` (the last variant) and `Weekday` as data; `TriggerRules` handles it and the `WallTime` stand-in is gone. A wall time's arithmetic takes its zone's rules as a value, `ZoneOffsets` (offsets from UTC, each from its instant on), in place of the old look-up handle `ZoneRules`; `refusal` takes whether the zone is known. A cadence value may be a wall time (`{hour, minute, zone, days}`).
- join-civil (narrowed by b15-schedule-3) | CROSS-NOTION | medium | No zone's rules reach an arming or a move yet (`NO_ZONE`, one place): `arm` refuses a wall time as a zone not known. The Gate looks a zone up outside the core and hands its `ZoneOffsets` in; then a due row can hold a wall time.
- join-T16 (resolved by b15-schedule-3) | CROSS-NOTION | light | The due row is stored by name (`Draft::in_form`; ids as one binary; optional and later fields with `serde(default, skip_serializing_if)`), read by `DueRow::from_row`. `Row::read::<DueRow>()`, still called in core-checkin, core-gate and core-run, reads the same row through an open-tuple reader on `DueRow` until those callers move; then `DueRowFields` is `DueRow` again.
- schedule-11 | CONTRACT-GAP | medium | `JobDeclRules::check` refuses a job the core arms by itself (an interval or a cadence key) declared at its subject: the core arms it about nothing, so no subject and no subject's place exist to fire at. Stands until those callers can hand a real subject and its place.
- schedule-6, schedule-9 | ORDER | light | Resolved. schedule-6: copying a Setting's lapse window into the row is the one reading in which both ARCH-0086 sentences hold. schedule-9: where a firing is judged is the row's `Location` (card T5); the place the Store keeps the row at is seam-T5.
- The marks that stay (schedule-1 to -5, -7, -10) keep their lines under "Not built as designed"; each is a place where the design's table or text is silent or contradicts itself, not a stand-in for code that is missing.

## Core wave, builder b15-schedule-1 (Tue 1 Dec 2026)

Points, one per line (`id | kind | weight | one line`):

- T5 | TYPE-GAP | medium | A job's arming now yields a `core_rows::scope::Location`: `Arming::location_of` gives `Location::Vault` for a job declared at the vault and `Location::At(arming.place)` for one declared at its subject; the due row keeps it through every move, and `DueItem::location` hands it to the Gate (CHOICE[T5]). The Store still wants a `Place` on every row, so a vault-level row is kept at the Gate's place of the vault's own rows (TRIAL[seam-T5]).
- join-T5 | CROSS-NOTION | medium | `DueItem::place` is kept for Run and the Gate's tick, which read it today; they move to `DueItem::location` (TRIAL[join-T5]).
- T17 | CONTRACT-GAP | heavy | `first_due_rows(jobs, in_force, arming, home_machine)`: values in, a part of the install's one batch out. Every job the core arms by itself gets its row and index entry, due at its first occurrence (at the install's moment for an interval with no first moment), armed by the core (no armer), each row expected absent. The row copies the declaration's `power` and `paid`, and `DueItem` carries them, so the Gate judges a firing under the pack's own Grant without reading the declaration. Property: `install::t17_a_packs_declared_jobs_are_due_at_the_first_tick_after_install_with_no_grant_by_hand`. The other half (the install commit calls it; the first tick runs the job) is the Gate's, tested by gate G1.
- schedule-8 | TABLE-GAP | light | Resolved: `due` reads the due index as a range up to the moment handed in (`View::scan_range`), not the whole index.
- seam-civil (resolved by b15-schedule-2) | TYPE-GAP | medium | The civil-time piece is copied (`civil.rs`: `CivilDate`, `Weekday`, `ZoneRules`, from `crates/oneiron-schedule-contract/src/civil.rs`), its one change the derive of an outside crate the workspace does not have. `core_decls::schedule::Trigger` has no wall-time shape, so `WallTime` stands in (TRIAL[seam-civil]) with the old trigger's civil arithmetic and its vectors in milliseconds; a due row cannot hold one until the seam adds `Trigger::Civil`. Zone rules are handed in; no clock and no zone table here.
- seam-T16 (resolved by b15-schedule-2, now join-T16) | SILENT | light | The due row's body is still positional (`Draft::of`, `Row::read`: three writes, one read, all behind `DueRow::from_row` and `write`). Adding `location`, `power` and `paid` changed its form; no vault of this workspace holds a due row yet. A field added later wants the stored form (`Draft::in_form`) first, so `#[serde(default)]` can hold.
- gate-jb-8 | CROSS-NOTION | light | The ignored walk test `item_8_a_job_wanted_once_follows_the_home_machine` (a due row that stays started when a receipt travels) is the Gate's: receipt ids and their travel, not the Schedule's moves. Still ignored after this change.
- SC1, SC5, SC8, SC11 | CROSS-NOTION | light | Properties of the formal pass held by the Gate's tick and Run (rotation among sources, bounded drains, a trigger satisfied by a queued Run, a paused host); the Schedule gives `due` in due order and one `work_key` per occurrence.

Builder: Claude Opus 5.5, wave 1, Sun 29 Nov 2026. Copy: `build/w1/schedule/core`. Read: DESIGN.md 3.14, 4.2 item 4,
4.3 item 7, part 5 (restore row); step 2 parts 3.9, 3.11, 4.3 to 4.5, 5.1 row 14; step 3 1.12, 1.13 (the copy brought
back), 1.14; ARCH-0086 1.1 to 1.4; LIFT-MAP section 8.

## Built

- **Table 1.12** as `DUE_ROW_LIFE`: states `Absent`, `Armed`, `Due`, `Started` (read from the row's times by `state_of`,
  as the table says a row has no state field); moves `Arm`, `AskForRunNow`, `Disarm`, `Start`, `Refuse`, `Finish`,
  `StopAtBudget`, `Fail`, `Lapse`, `Rebase`. The table's rows in its order ("any" of rebase is three rows), then five rows
  the table lacks, marked TRIAL (schedule-1, schedule-2). `INVARIANTS`: SC-1 to SC-9. Every move calls the table before
  it builds its batch.
- **The declaration of a job**, `JobDecl` (the pack contract's handle; Pack holds it as data): name; `When` (a fixed
  interval, a one-time deadline, a trigger named per arming, or a Setting key that holds the cadence); `Late` (run once
  late, or lapse after a fixed window or a window held by a Setting key); `wakes_stopped_vault`; `Backoff`; `RunsOn`
  (every machine, or the home machine only); `may_be_taken_again` (read by Run); `ArmBy` (the core, or a power over the
  class of job, judged by the Gate). `check()` refuses an interval of zero, a back-off of zero (SC-9) and a home-machine
  job that may not be taken again (CHOICE C12).
- **The due row**: table `schedule.due`, key = job name, 0x00, subject id. It holds the job, the subject, a copy of the
  trigger, a copy of the lapse window, the back-off and the wake flag (so firing reads no Setting and no declaration), the
  occurrence it serves, the resume and run-now times, the start marker, the last finish, failures, cursor, the armer and
  its Grant, the copy that armed it, a retry (reason, tries) and whether the refusal notice was owed. **The due index**:
  table `schedule.due_index`, key = due time u64 big-endian, then the row key, so key order is due order. One helper
  writes both in every move, with an expectation on the prior row's version (SC-1). `index_faults` checks SC-1 over a view.
- **Moves** (each gives a `Batch`): `arm`, `arm_jobs_in_force` (first commit, install, `open`), `arm_again_from_changed_key`
  (a key's hook as data: takes the new `Value`, gives the batch), `arm_retry`, `ask_for_run_now`, `disarm`, `start`,
  `refuse`, `finish`, `stop_at_budget`, `fail`, `lapse`, `rebase`.
- **Reads** (pure, write nothing): `due(view, now, this_copy)` in due order, each with a verdict (start or lapse) and all
  the firing needs; `started`; `next_wake` (the host's idle call); `after_absence(row, now, away, this_copy)`, the two
  rules of DESIGN.md 3.14 and the rule for a copy that has not joined as one function.
- `kinds()`: both kinds stay on one machine (step 3 1.12: a due row "never leaves the install that runs the job"); the due
  row is `Live` over a live vault, the index `NotImaged` (ARCH-0086 1.3). `words()`: 13 words. A marker of work owed,
  `schedule.notice_firing_refused`.
- By invariant: SC-1 the one write helper, checked after every applied batch in the tests; SC-2 `Trigger::next_after` in
  `finish`; SC-3 deadlines fire late in index order, `lapse`; SC-4 `rebase`; SC-5 `armed_on` and `ThisCopy`; SC-6 `due`
  is an answer, `start` owes nothing; SC-7 the armer carried to `tick`, `refuse`; SC-8 `not_due` and the row's own floor;
  SC-9 the back-off, never zero.

## Not built as designed

- **schedule-1** Step 3 1.12 has `arm` only from absent and `disarm` only from armed. But its own row says a key's hook
  arms the job (the row exists, in any state), and a row whose time has come is as disarmable as one that waits. Built:
  rows armed/due/started `--arm-->` armed (started stays started) and due `--disarm-->` absent. A started row is not
  disarmed; its Run is cancelled first.
- **schedule-2** The row "refuse" starts from due, but the row "start" writes the marker before the work and the armer's
  power is looked up in `call`, which comes after the start (step 2, 4.4 `tick`). Built: refuse also from started.
- **schedule-3** SC-5 says no due row "that came with the image" starts, but nothing in a row says where it came from, and
  `joined: bool` alone cannot tell the image's rows from a row the copy armed after it landed (the join's own retry).
  Built: each row keeps `armed_on`, the storage id of the copy that armed it, kept by every move; the Gate hands
  `ThisCopy { id, joined }`. A due row never travels, so a row armed on another copy came with an image.
- **schedule-4** "A start marker found at the next pass is a run that was interrupted" (ARCH-0086 1.3) holds when the run
  happens inside one pass. With every firing a Run (C12), a run may span passes or park; the marker alone cannot say
  whether the try is still open. Built: `started()` lists the rows with a marker; `tick` asks Run and calls `fail` only
  when the try closed without a result.
- **schedule-5** The design does not say where a job armed again counts from. The engine makes a re-armed job due at once,
  which runs a late job twice when the tick comes before the changed key (see trial point 2). Built: a changed trigger is
  due at its first occurrence after the last run.
- **schedule-6** (resolved in the core wave: the only reading that keeps both sentences) ARCH-0086 has `Late::Lapse(Setting)`, and "the runner never reads settings". Both hold only if the window
  is copied into the row like the trigger, and its key's hook arms the job again. Built so.
- **schedule-7** `core_setting::Value` has no trigger type. Built: a cadence value is `Map {every_ms, first_at_ms?}`,
  `Map {at_ms}` or a wall time `Map {hour, minute, zone, days}` (`Trigger::from_value`, `to_value`); a lapse window is `Int` milliseconds. The Setting builder must declare
  cadence keys of this form.
- **schedule-8** (resolved in the core wave) "A scan by time is a prefix scan": the index key starts with the due
  time, so its key order is due order; `due` now reads it with `View::scan_range` up to the moment handed in.
- **schedule-9** (resolved in the core wave by card T5's `Location` and seam-T5) The design gives a due row no place; the Store's form puts one on every row, and the firing needs one
  (trial point 3). Built: `Arming.place`, kept on re-arm, given back in each `DueItem`.
- **schedule-10** Two tables retry a failed firing: Schedule's back-off (SC-9) and Run's "next try" (RN-5). Built: a
  retry by back-off keeps the occurrence, so `DueItem::work_key()` is the same and Run's enqueue returns the run that
  exists; whether Run then makes a next try or the Schedule's firing is a new piece of work is for the lead with Run.

## The three trial points

1. **A due row that travels cannot be fired "once, on one machine" without Run.** Two machines would each read their own
   copy, each see it due, and each write its own start marker in its own Store; a marker reaches the other machine only
   after the fact. So the design keeps the row on one machine (`kinds()`). What the Schedule must leave to Run: naming one
   executor on the work's row with a lease end and a fence number, which travels; the claim in one transaction on that
   machine (RN-2); the journal entry "started" before the work, which is what keeps a try from starting twice after a
   crash (RN-1, RN-9) — the Schedule's marker says only "a start was written here and no end", never whether an effect
   left (unconfirmed, RN-4; GA-5); the take-over when a lease runs out, only for work that may be taken again (RN-5); and
   settling two executors after a split (RN-12). Even on one machine "once in the vault" is not the Schedule's: such a job
   has its row on the home machine, and two machines acting as home (1.13) both fire it, so `check()` requires "may be
   taken again" (C12). The Schedule gives Run one work key per occurrence.
2. **"Counts on from now" when the cadence Setting changed while the vault was down.** The Setting travels, the due row
   does not; the change arrives by `receive` after the vault is up, and until the hook arms the job again the row fires
   from its old copy, as designed. If `tick` comes first, the job runs once on the old trigger and counts on along the old
   grid, then the hook arms it with the new one; if the change comes first, the job is armed again, is late, and runs
   once. With the rule built (count the new trigger from the last run), both orders run it once and the next due time is
   within one new period after now (test: next due 140 in one order, 120 in the other). So "now" counts with whichever
   copy the row holds when it runs; the design does not say which, and the two orders give different next times. A
   restore cannot split them: the hook writes the due row in the commit of the change (seam 9), so an image never holds
   a cadence and a due row that disagree.
3. **A due row needs a place.** The Store wants one on every row; `call` judges the firing at a place (DESIGN.md 4.3
   item 2) and looks the armer's power up there (SC-7); a list of schedules is a read the view narrows by place. The
   Schedule itself never compares places. For a job about nothing (the core's upkeep) the Gate must still pick one;
   `Place::whole_world` names one world, and a vault with several worlds has no single place for "the vault".

## What runs on a copy that has not joined

Built by the page (ARCH-0038 `#restore-unjoined-work`) and step 3 1.13: no due row that came with the image starts,
none of them wakes the vault, and `after_absence` says `WaitsForJoin`. That includes the core's own upkeep jobs that
came with it. A row the copy arms after it landed (Replica's retry of the join's exchange) does run. The design leaves
open: which jobs are upkeep of the copy itself and may run before the join (step 2, 3.11 leaves the list to step 3;
step 3 1.13 names only the copy's own drains, which are markers, not due rows; today's code lets some run,
`src/attempt_queue/engine/unjoined_hold.rs`); and the join's own work when it is a periodic job that came with the image:
by the page it waits, so Replica must arm the join's work as a new row on the copy. A declared field "runs before the
join" would be where such a list goes; not built, since the design adds no exception.

## Open questions and choices marked

`OPEN[B2-02]` (lib.rs, `kinds`); `CHOICE[C12]` (declaration.rs `check`; moves.rs `start`); `CHOICE[C35]` (moves.rs
`refuse`); `CHOICE[C55]` (row.rs `floor`). TRIAL ids schedule-1 to schedule-10 as above.

## Old-fix properties

The ids of brief 15's table (the formal pass), not the design's SC-1 to SC-9. A test that holds one names it in its doc
comment: SC2, SC3, SC4, SC6, SC9, SC10, SC12 and SC13 (`src/tests.rs`). These fell away from this crate:
- SC1 (passes rotate among ready sources): held by the Gate's tick (`core-gate`, `src/tick/`); the Schedule hands back
  `due` in due order and nothing about sources.
- SC5 (a drain commits nonempty bounded batches): held by the Gate's tick (`core-gate`, `src/tick/`); each move here
  returns one batch for one row.
- SC7 (a firing uses the Settings in force at its start): held by Run (`core-run`), which resolves Settings when a run
  starts; the Schedule copies only the cadence and the lapse window into the row at arming.
- SC8 (a trigger is satisfied by a durably queued Run): held by Run (`core-run`) and the Gate's tick, which queue the
  Run; the Schedule gives one `work_key` per occurrence.
- SC11 (a paused or stopping host starts nothing new): held by the Gate's tick (`core-gate`), which owns the host's
  state; the Schedule has none.

## Invariants not tested here

- SC-6, its second half (`tick` claims each as a Run and passes it through `call`): the Gate's and Run's.
- SC-7, the look-up of the armer's Grant as it fires: the Gate's; here only the armer carried to `tick` and `refuse`.
- SC-8, a recording clock that jumps back across commits: the Gate's floor; here only the row's own start and end.
- SC-5 at `call` (no send leaves an unjoined copy) and for runs that came with the image: the Gate's and Run's.
- SC-1 across a crash: the Store's one commit (ST-2); here the batch holds both writes.

## Left to build

- Wall-clock triggers in a due row: the seam has `Trigger::Civil` and `TriggerRules` its arithmetic over a zone's
  rules handed in as a value; the Gate's look-up of a zone and its hand-over into the moves is join-civil.
- The declarations of the verbs `vault.schedules.list/arm/disarm/run`: the form of a verb's declaration is Pack's.
- Removing the rows about an erased subject, or armed by an erased person (the engine's `erase_schedule_subject`,
  `erase_schedule_actor`): seam 8 does not name due rows; nothing needs it yet.
- The engine's `pulled_to`/`due_by`, `once_per_pass`, `at_open`, `Drive::Host`, `runs_here`: the design is silent.
- A cadence that differs by place: the hook takes one value for every row of the job (ARCH-0086 reads the key at the vault).

## Lifted

- `trigger.rs`: `Trigger::first_due`, `next_due` (here `next_after`), the refusal of a zero interval, `retry_after`, from
  `crates/oneiron-schedule-contract/src/trigger.rs`; seconds became milliseconds; the `Civil` shape takes its
  zone's rules as a value. `civil.rs`: `CivilDate` from `crates/oneiron-schedule-contract/src/civil.rs`, its look-up
  handle `ZoneRules` replaced by the value `ZoneOffsets`.
- `row.rs`: the fields of `ScheduleRow` and `due_at` from `crates/oneiron/src/schedule/arm.rs:33-104`; the two key layouts
  from `arm.rs:117-147`; `next_occurrence` and the back-off and interruption handling of `start_in_txn` and `finished`
  from `crates/oneiron/src/schedule/run.rs:518-700`, rewritten as moves that give batches.
- Not lifted: `JOBS` and `WAIT_WHILE_UNJOINED` (P41), the separate timers (P34 to P37), the engine's direct writes. The
  engine has no rebase; `rebase` is written from ARCH-0086 1.3.

## For the lead

- Store: `View::scan_range` serves "what is due" (schedule-8, resolved); `next_wake` still scans the index from its start.
- Setting: declare cadence keys of the form of `Trigger::from_value` and lapse windows as `Int` ms (schedule-7); a key's
  hook as data names the jobs, and the Gate calls `arm_again_from_changed_key` with the new value in the commit.
- Gate: hand `ThisCopy` (this copy's storage id and Replica's "joined") and `Arming.place`; call `arm_jobs_in_force` in the
  first commit, at an install and at `open` (with "is this the home machine"); call `rebase` when a restore lands; apply
  `start` before the claim; call `refuse` when the armer's power is gone, before or after the start; for a row in
  `started()`, ask Run and call `fail` when the try closed without a result.
- Run: enqueue with `DueItem::work_key()`; read `JobDecl::may_be_taken_again`; settle schedule-10.
- Replica: a retry is `arm_retry` with a deadline job of its own and a reason word; no timer of its own.
- Pack: hold `JobDecl` in the bundle and call `JobDecl::check` at install.
- No outside crate added.

## Size

Code 1,522 lines (`src/*.rs` without the tests), tests 567 lines (`src/tests.rs`), 25 tests, all pass. Last runs, warm:
`nice -n 10 cargo check -p core-schedule` 0.26 s, `nice -n 10 cargo test -p core-schedule` 0.56 s (first cold check 8.7 s).

## The fan-out: a marker keeps its occurrence (need TAG-N7)

- TAG-N7 | FAULT | heavy | mended: an arming made again under a start marker (`arm_about` in flight, `arm_again` from a changed key) moved `next_due`, by which Run finds the work of the firing in flight; `armed_again` now leaves `next_due` alone under a marker and keeps the new trigger, and `finish` takes the next due time from it. A failure in between backs off and fires the same occurrence again. No field was added to the stored form.
- TAG-N7-2 | FAULT | light | mended: a lapse of the occurrence in flight removed a one-time row whole, and with it an arming made again under its marker; `lapse` now keeps the row, due at that arming, as `finish` does; `tests_about_row.rs`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A disarm that meets a run in flight forgets the arming made again during that run, so the run's end leaves nothing armed. Guard: `tests::about_row::a_disarm_in_flight_leaves_nothing_armed_when_the_run_ends`. Break: in `src/moves.rs`, `forget_arming_in_flight`, `row.armed_again_in_flight = false;` becomes `row.armed_again_in_flight = true;`.
- **read/write beyond grant**: after an owner's restore, no missed repeat runs, not even once; a one-time deadline stands. Guard: `tests::t5_a_due_row_keeps_its_jobs_location_the_vault_or_its_subject_through_every_move`. Break: in `src/row.rs`, `rebased`, `return Ok(None);` becomes `let mut row = self.clone(); row.next_due = now; return Ok(Some(row));`.
- **cash leaves**: after an owner's restore, no missed repeat runs, not even once; a one-time deadline stands. Guard: `tests::sc_4_after_an_owners_restore_no_missed_repeat_runs_and_a_deadline_stands`. Break: in `src/row.rs`, `rebased`, `row.next_due = next_due;` becomes `let _ = next_due;`.

## Trial points audited for Wave 0 strict marks gate

- **TRIAL[schedule-11]** `core/core-schedule/src/declaration.rs:43`: jobs without a subject/place are refused until `first_due_rows`/`arm_jobs_in_force` supply a real subject.
