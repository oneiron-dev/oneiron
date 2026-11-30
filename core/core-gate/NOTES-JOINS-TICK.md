# core-gate: the joins the tick owes to Schedule and Run

Seconds of `cargo check -p core-gate` after a one-line edit: 0.39 by `tools/crate_seconds.sh` (1.8 to 2.2 after an edit of a file of the tick, on a shared machine). Seconds of `cargo test -p core-gate`: 10.03. Lines of Rust in the crate: 21,806 (21,512 before; 230 of the 294 new lines are the four tests).

Changed: `src/tick/waits.rs`, `src/tick/due.rs`, two places of `src/call.rs` (and one initializer in `src/call/hands.rs`);
tests in `src/tick/joined.rs`. The Gate is not rewritten: each join is the call the notion's crate asks for, made where the
old call stood.

## Built

- A woken try goes on with this process's worker: both wakes of the tick (`waits::wake_from`, `due::end_held_firing`) call
  `core_run::wake_held_by` with `due::worker(gate)`. The recovery of an earlier boot's tries, which the same tick runs one
  step later, no longer takes a try this process woke after a reopen for one it found.
- A Grant taken back ends the open tries under it: `waits::grants_rechecked`, inside the step "lapsed". For every claimed,
  running or parked try of this machine whose record names a Grant, the Gate looks the Grant up and hands the answer to
  `core_run::grant_rechecked`; a try whose Grant was taken back is closed as revoked in a commit of its own. The stop asked
  of a running try, Run's answer to the Schedule and the notice to the armer follow by the steps that were there.
- A firing is judged at its job's location (card T5): `due::fire` sends `DueItem::location` as the call's place; the
  firing's own commits and the run's rows stay at `DueItem::place`, where the Store keeps the due row.
- A due row is read through `core_schedule::DueRow::from_row` everywhere in the tick and its tests.
- Read coverage, the first part: a body's answer keeps the rows its view served (`call::BodyOut::served`), and both closes
  of a firing's try join `core_run::close_read`.

## Points

- join-rc-wire | CROSS-NOTION | medium | `BodyOut::served` is kept and not yet handed to `core_run::record_served`: the step of a try lands in `call::write`, and recording there before anything reads or drops the rows would leave `run.served` rows behind every firing (TRIAL[join-rc-wire]).
- join-rc-asked | CONTRACT-GAP | medium | A pack cannot tell the core what a try was asked to read: the body's answer has no field for it. Both closes of a firing's try join `close_read` with nothing asked, so no `run.read_coverage` row is written through the Gate yet (TRIAL[join-rc-asked]).
- joins-tick-1 | TYPE-GAP | medium | The Grant's fold says "ended" and not how. The recheck reads "ended, and no end by time has passed" as taken back; a Grant taken back and then passing its end by time between two ticks is read as run out, and its try goes on (RN-16 would land its result under the giver).
- joins-tick-2 | CONTRACT-GAP | medium | The recheck knows only the Grant in a try's record, which is the armer's. A pack's job armed by the core names none, so taking the pack's own Grant back does not end its parked or running try; the act is refused when it is judged again.
- joins-tick-3 | SILENT | light | A Grant this machine's fold does not hold leaves its try open: only a take-back the fold has seen ends work.
- joins-tick-4 | CROSS-NOTION | light | The tries of the Run kind `gate.send` are left out of the recheck: the effect step looks their Grants up again before each send and ends the intent and the hold with the try.
- joins-tick-5 | TYPE-GAP | light | A call names a place and not a location, so a firing at the vault's level is judged at the Gate's place of the vault's own rows (the same place the Schedule's arming gives such a row today).
- joins-tick-6 | ORDER | light | The recheck runs inside the step "lapsed", after the recovery of an earlier boot's tries and before the leases: a try closed as revoked is left out of the lapse that follows in the same tick.

## Where a stopwatch or a counter will hang

- `waits::tries_here`: rows of `run.try` decoded in one tick (it grows with the vault's age).
- `waits::grants_rechecked`: tries rechecked and tries revoked in one tick.
- `waits::wake_from`: tries woken in one tick, and the length of the feed page read.
- `due::fire_one`: commits of one firing (claim, act, close).

## Tests added (each on a vault in a temporary folder, through `Gate::open`, `Gate::call` and `Gate::tick`)

- `a_held_firing_parked_before_a_reopen_goes_on_after_it_and_the_same_act_ends_once`: the promise of gate G1 case 3.
- `a_try_parked_before_a_reopen_and_woken_from_the_feed_is_this_processs_and_the_same_tick_leaves_it`: the door of `wake_held_by`.
- `a_grant_taken_back_ends_the_reserved_and_the_running_try_under_it_at_the_next_tick`: the ruling on a Grant taken back.
- `a_firing_is_judged_at_its_jobs_location_and_not_at_the_place_its_due_row_is_kept`: card T5.
