# core-gate: the joins the tick owes to Schedule and Run

Seconds of `cargo check -p core-gate` after a one-line edit: 0.41 by `tools/crate_seconds.sh` (0.41 to 0.73 across three runs on a shared machine). Seconds of `cargo test -p core-gate`: 8.83 (8.8 to 15.7 across the three runs). Lines of Rust in the crate: 22,598 (22,110 at the start of the second run; 21,512 before the first). Of the 488 new lines of the second run, 327 are tests.

Changed in the second run: `src/tick/waits.rs`, `src/tick/due.rs`, `src/tick/markers.rs`, `src/tick.rs`, `src/call.rs`,
`src/effect/step.rs`, one line of `src/open.rs`, one initializer in `src/call/hands.rs`; tests in `src/tick/joined.rs`.
The Gate is not rewritten: each join is the call the notion's crate asks for, made where the old call stood.

## Built in the first run

- A woken try goes on with this process's worker: both wakes of the tick (`waits::wake_from`, `due::end_held_firing`) call
  `core_run::wake_held_by` with `due::worker(gate)`. The recovery of an earlier boot's tries no longer takes a try this
  process woke after a reopen for one it found.
- A Grant taken back ends the open tries under it: `waits::grants_rechecked`, inside the step "lapsed". For every claimed,
  running or parked try of this machine whose record names a Grant, the Gate looks the Grant up and hands the answer to
  `core_run::grant_rechecked`; a try whose Grant was taken back is closed as revoked in a commit of its own.
- A firing is judged at its job's location (card T5): `due::fire` sends `DueItem::location` as the call's place; the
  firing's own commits and the run's rows stay at `DueItem::place`, where the Store keeps the due row.
- A due row is read through `core_schedule::DueRow::from_row` everywhere in the tick and its tests.

## Built in the second run

- A firing that was revoked does not go on. `markers::settle_one` asks `waits::firing_revoked` before it resumes a firing's
  held act: when the firing's latest try was closed as revoked, or the Grant its record names was taken back since it
  parked, the held act is dropped with Run's word `run.grant_gone` instead. The second half is needed because the tick
  runs the settled asks (step 2) before the recheck of the Grants (step 5), and the resume itself judges the pack, not the
  armer.
- The tick that revokes a parked try drops the held act the try waited on, and Check-in withdraws its ask: nobody is asked
  about an act that can no longer run.
- The recheck of the Grants runs before the recovery of an earlier process's tries: first in the step "lapsed", and at
  `open` before Run's `after_restart` (`tick::recheck_grants`, called from step 7 of `open`). A try under a Grant taken
  back ends as revoked, not as lapsed or unconfirmed.
- The tick that revoked a try answers the Schedule for it in the same step (`due::answer_started`): the due row of a revoked
  claimed or parked firing is not left started until a later tick.
- Run's `waking` is the one filter of the wakes. The Gate's own filter (`signalled_after_park`) is gone: Run wakes a wait
  only on a change that landed after the commit the park was judged on.
- The live claim of a send's try is `core_run::claim_under_grant` with the Gate's verdict that the act's Grants stand
  (`effect/step.rs`, `grants_stand`: the commit door's rule). A claim Run refuses ends the intent as a power that ended does.
- Read coverage. A body says with its answer what its try was asked to read (`core_pack_api::Answer::asked`). Where the
  step of a firing's try lands (`call::write`), what the body's view served is recorded for the try
  (`core_run::record_served`, in the step's own commit). The asked value goes back to the tick with the answer
  (`call::run_step`, `call::resume_held_step`), and both closes of a firing's try join `core_run::close_read` with it: one
  `run.read_coverage` row per source asked, in the commit that closes the try. After the close the served rows are dropped
  in a commit of their own (`due::drop_served_of`), only when the try was served something.
- A firing run as a verb that reads its place from the frame of its input carries the place it is judged at in that frame.

## Points

- joins-tick-1 | TYPE-GAP | medium | The Grant's fold says "ended" and not how. The recheck reads "ended, and no end by time has passed" as taken back; a Grant taken back and then passing its end by time between two ticks is read as run out, and its try goes on (RN-16 would land its result under the giver).
- joins-tick-2 | CONTRACT-GAP | medium | The recheck knows only the Grant in a try's record, which is the armer's. A pack's job armed by the core names none, so taking the pack's own Grant back does not end its parked or running try; the act is refused when it is judged again.
- joins-tick-3 | SILENT | light | A Grant this machine's fold does not hold leaves its try open: only a take-back the fold has seen ends work.
- joins-tick-4 | CROSS-NOTION | light | The tries of the Run kind `gate.send` are left out of the recheck: the effect step looks their Grants up again before each send and ends the intent and the hold with the try.
- joins-tick-5 | TYPE-GAP | medium | A call names a place and not a location, so a firing at the vault's level is judged at the Gate's place of the vault's own rows; a Grant that reaches only that place lets a vault-level job through. The mend is a location in the call's request and in the judgement.
- joins-tick-6 | ORDER | light | The recheck is the first thing of the step "lapsed" and of the recovery at `open`; the settled asks run three steps before it in a tick, which is why the resume asks `firing_revoked` itself.
- joins-tick-7 | CONTRACT-GAP | heavy | What a try was asked to read is held by nobody between the step's commit and the close: it travels by value inside one tick. A process that ends between the two leaves no row of read coverage for that try (a missing row means "not known"), and the next firing finds the act applied and runs no body. A row of Run's written with the step would hold it.
- joins-tick-8 | SILENT | medium | The rows of what a try was served are dropped only after the two closes of a firing that the tick lands itself. A try closed by the recovery, a revoke, a stand-down or a stop keeps its served rows (there are some only when a step landed and the close did not follow in the same tick).
- joins-tick-9 | SILENT | medium | Run refuses the record of served rows for a try under a fence that no longer stands (RN-3). The act still lands and only the record is left out (TRIAL[join-rc-fence]); refusing the act would be a check no brief names.
- joins-tick-10 | CROSS-NOTION | light | Rows a firing's body reads through an inner call of another verb are served to that inner act, which is a step of no try: they are not in the try's record, so its read coverage does not count them.
- joins-tick-12 | CROSS-NOTION | light | "The Grant stands" is read in four places of the Gate by three rules: the commit door and the claim of a send's try (not held as ended), the recheck and the resume of a firing (not taken back; an end by time is no take-back), the start of a firing (standing and not past its end). The claim's rule is a second writing of the commit door's.
- joins-tick-11 | CROSS-NOTION | light | The closes that are not joined to read coverage: the leases and the recovery (not always a close), a revoke, a stand-down, a confirmed stop, and every close of a send's try. No body is in the room there to say what was asked; a send's try runs no pack body.

## Marks

- Resolved in the second run: `TRIAL[join-rc-wire]`, `TRIAL[join-rc-asked]`, `TRIAL[gate-j2-15]`, `TRIAL[gate-j2-11]` (`open` runs Run's recovery now; the tick's own call takes what that one left).
- Added: `TRIAL[join-rc-fence]` (`call.rs`, point joins-tick-9).
- The Gate's side of `TRIAL[join-run-26]` is done for the live path and the tick's tests; the mark sits on `core_run::claim`, which two tests outside the tick still call.

## Where a stopwatch or a counter will hang

- `waits::tries_here`: open tries of this machine read in one tick.
- `waits::grants_rechecked`: tries rechecked and tries revoked in one tick, and at one `open`.
- `waits::wake_from`: tries woken in one tick, and the length of the feed page read.
- `due::fire_one`: commits of one firing (claim, act, close, and the drop of the served rows).
- `call::served_to_the_try`: rows recorded for a try in one step.
- `due::drop_served_of`: one scan of the try's served rows after every close of a firing.
- `settle::settle_holds`: tries that carry a hold read in one tick (Run's scan, which grows with the vault's age).

## Tests (each on a vault in a temporary folder, through `Gate::open`, `Gate::call` and `Gate::tick`)

First run:
- `a_held_firing_parked_before_a_reopen_goes_on_after_it_and_the_same_act_ends_once`: the promise of gate G1 case 3.
- `a_try_parked_before_a_reopen_and_woken_from_the_feed_is_this_processs_and_the_same_tick_leaves_it`: the door of `wake_held_by`.
- `a_grant_taken_back_ends_the_reserved_and_the_running_try_under_it_at_the_next_tick`: the ruling on a Grant taken back; since the second run it also holds that the revoking tick answers the Schedule.
- `a_firing_is_judged_at_its_jobs_location_and_not_at_the_place_its_due_row_is_kept`: card T5.

Second run:
- `a_go_does_not_resume_a_parked_firing_whose_armers_grant_was_taken_back_before_the_tick`: the door of the resume.
- `a_revoke_of_a_parked_firing_drops_its_held_act_and_a_later_go_is_refused`: the held act goes with its try.
- `a_grant_taken_back_before_a_reopen_ends_the_earlier_processs_try_as_revoked_and_not_unconfirmed`: the recheck before the recovery, at `open`.
- `a_hold_still_held_whose_try_ended_done_is_settled_whole_at_the_tick_and_only_once`: the door of the late settlement of a hold.
- `a_firing_that_reads_its_source_leaves_one_row_of_read_coverage_at_its_close_and_no_served_rows`: read coverage through the Gate.
- `a_held_firing_that_reads_its_source_at_the_resume_leaves_its_row_of_read_coverage_too`: read coverage at the other close of a firing's try.
- `a_job_run_as_a_verb_that_reads_its_place_from_the_inputs_frame_fires_at_the_place_it_is_judged_at`: the door of such a job.

No test of its own: the claim of a send's try under the Gate's verdict. A claim Run refuses ends the intent with the same
word the commit door gave before, so no test can tell the two apart; the tests of the effect step pass unchanged.
