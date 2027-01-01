---
name: parked
description: Settle the open conflicts that wait, a page at a time, each by one bound verdict.
---
# Parked conflicts (job `dreamer.parked`)

## Read first
The keys of every wake.

## Steps
1. Page the open conflicts with `consolidate.conflict.page`.
2. Rule each conflict the cases admit, one verdict of the Dreamer's model for each ask.
3. Land the rulings of this wake together with `consolidate.conflict.settle`.
4. Write the note: one line for each conflict ruled, skipped or refused, with its receipt. End.

## Cases (old `crates/oneiron-dreamer/src/conflict_settle.rs`, `conflict_settle/ask_state.rs`)
1. Take up to eight conflicts after the place the last wake stopped, and wrap to the oldest.
2. Skip a conflict whose values the page left out, and one whose settlement was reverted: both stay parked for
   the owner. You settle only a conflict that names no revert.
3. Rule a conflict whole; when one ask does not hold it, rule it in pages and rounds, in the order of its rows,
   and land nothing of it until its last round answered. A row wider than a page goes whole on a page of its own.
   The options of an ask are: hold both, dismiss, or keep one of the rows the ask names.
4. Each ruling is rechecked when it lands: its marker, its members, its hold and its settlement. One that no
   longer holds is refused and lands nothing; go on with the rest.
5. A repeat settles nothing twice: a settled conflict no longer opens, so no later page offers it.
6. One item is planned for each decided set. A refused or unfinished step ends the whole plan of that set with an
   error that names the set: no partial plan, no second try in this wake, no other way.
7. A conflict that could only be settled by lifting a restriction on someone's access stays parked unless the
   consolidation pack's own key for that is on; it is off by default, and the refusal names it.

## Waits
The page and the settlement (`consolidate.conflict.page`, `consolidate.conflict.settle`) are verbs of the
consolidation pack, which has not landed: until they stand, this job ships switched off.

## Verbs
`setting.read`, `consolidate.conflict.page`, `consolidate.conflict.settle`, `memory.put_entity`,
`memory.edit_document`.
