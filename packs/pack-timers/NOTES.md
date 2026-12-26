# pack-timers: notes

Timers and watches: `timers.fire` fires plain timers under this pack's own Grant alone; `timers.fire_watch`
declares `runs_armers_program`, the core's one stated exception, so each firing runs the armer's pinned program
through `codemode.execute` as the armer (with Grants read at firing time and nobody present), while the pack's own
row writes (`timers.watch`, `timers.occurrence`) and `dispatch.wake` stay under this pack's own Grant alone.

## What it is made of
- `timers.timer`, an entity of Memory's: its label is the timer's words. `timers.plan`: how it is set.
  `timers.occurrence`: one row for the next occurrence and one for the last that fired. The two tables hold no word of
  the timer and are keyed under it, so an erase of the timer takes them.
- The job `timers.fire`, armed about ONE occurrence, at the place of its timer (`Answer::arming`). A firing calls
  `dispatch.wake` for the armer, writes what became of the occurrence and arms the next.
- There is no clock and no scheduler here. A body arms one moment, so the occurrence after a firing is reckoned here,
  by the core's own rule: `src/tests.rs` holds the two to be one over generated times and zones.

## The rule for a late firing
The core's `Late::Run`, the default of a job: a firing missed while the home was down runs once, late. The next is the
first of the trigger's own times after now, as in the core's rule for a repeating job.

## Choices
- **The occurrence is the row a firing is about, and the cause of its wake.** `dispatch` keeps one wake for one agent
  and cause: were the timer itself the cause, the second firing would find the first one's wake and wake nobody. One row
  an occurrence is also what makes a firing that is tried again, or tried on two machines, one wake. The timer's own
  row is the wake's `from`.
- **How a timer is set and what became of an occurrence are two tables**, because people write the one and the pack the
  other: a firing on one machine never writes over a pause made on another. Each occurrence names the act that set the
  timer so; one left armed by an earlier setting wakes nobody.
- **Since when a timer is in its state is kept on its plan** (`since`, shown by `timers.read` and `timers.list`), and
  an act that leaves the state as it is leaves the moment too: a new `when`, a pause of a paused timer. The plan's own
  stamp would not do: a new `when` writes that row as well. A plan from before the field reads as it was written, and
  shows no moment until its timer next enters another state. `PACK.md` does not name the field: its bytes are part of
  the pack's pin.
- **Not `schedule.arm`.** That verb of the core has a floor of one second built in and takes no wall time from a caller,
  and what it hands a firing names no armer. **Not a job that calls `dispatch.wake` by its declaration** either: no
  argument it can name is the armer or the occurrence.
- **`timers.resume` is one verb more than the row lists**: a pause needs its end. It is also what undoes a disarm.
- The last one fired of a timer is kept, and no history: its wakes stand with `dispatch`.
- `timers.list` answers a form with one field, `timers`, so that what a watch last answered can stand on a line of the
  same read.

## Limits
- **On a vault whose Owner has written no mode row, every wake waits for his yes**: a pack's own act starts at "always
  ask". It is the core's rule for every pack that wakes, and this pack leaves it as it is. The Owner's row "reversible
  work never asks" lets the timers of a vault ring by themselves.
- **"Woken" is a wake recorded by `dispatch.wake`, once.** What starts a run from a recorded wake takes a held task or a
  turn of Talk; nothing in the tree starts one from a timer's yet, and nothing tells a human of theirs.
- A timer is its armer's. The Owner ends another's by erasing or archiving its row. An archived timer drops the
  occurrence it comes due with; brought back, it is armed with nothing due until its armer resumes it.
- A timer fires on the machine it was armed on. Two machines apart may each fire one occurrence, for one wake. A
  one-time timer that is paused and resumed on both, apart, may ring twice. This is read from the code and not tried on
  two machines.
- After an Owner's restore, a timer that came due in between fires late, once. The core's own repeating jobs skip what
  a restore missed; each arming of a body's is a one-time deadline, which stands.
- An armer who has left the vault is still woken until the Owner ends the timer.

## Five-Loss Guard List

- **read/write beyond grant**: A watch cannot be armed with another person's kept program or skill, even in the same project. Guard: `tests/timers_and_watches.rs::a_watch_cannot_run_as_another_person`. Break: in `src/body.rs`, `own_program`, `if row.stamp.who != armer {` becomes `if false && row.stamp.who != armer {`.
