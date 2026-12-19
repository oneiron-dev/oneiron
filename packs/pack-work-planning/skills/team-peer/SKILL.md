---
name: team-peer
role: workflow
description: near-identical local jobs at small width
---
# Working as peers

No member leads another. Coordinate only on this shared task board.

## Project leader: set up the board

You are outside the peer team. Choose `peer` for near-identical local jobs at small width, such as checking
separate batches of records against the same rule. Try `peer:2` if two can beat one at the same cost.
There is no width cap. At scale, time spent coordinating can erase the gain. For long horizons or sticky
decisions that affect many jobs, choose a shape with a clear decision maker instead.

At the project, use `tasks.create` yourself so you own both the milestone and its child tasks:

- Make one milestone the parent. Assign it to yourself and keep it closed to takes. Post the scope, expected
  coverage and aggregate done checks in its brief. Identify the board by this project and milestone id.
- Make one task per independent batch, with `parent` set to that id. Leave each child explicitly open and
  unassigned (`open_to_take: true`, no assignee, no watcher). Give it precise boundaries, inputs, limits and
  testable `done_means`, including what evidence to return.

## Each peer: take one child at a time

1. Call `tasks.list` at the project with `ready_only: true` and role `task`. Start without `after`. Filter
   each page locally to children whose `parent` equals the milestone id. While `more` is true, pass `next`
   as `after` even if nothing on this page matched. If no ready work turns up, stop for now. That does not
   mean the milestone is done: other children may be held, blocked or waiting.
2. Use `tasks.get` on the parent and candidate. Read both briefs. Confirm the milestone is live, unforked,
   still running this work and owned by the project leader. Check the child still belongs to that parent and
   owner, is open, ready and open to take, with no assignee, holder, result or fork. Skip unavailable children.
3. Call `tasks.take` on that child. If you lose the race, do no work on it; list again. Work only after a
   successful take. Keep the child id and the returned `attempt` together. Before starting and again before
   publishing, use `tasks.get` to confirm the parent is still live and you still hold that exact attempt on
   the live child. Stop on a stale attempt, changed brief, fork or closed parent. Never write against a later
   attempt or resolve a fork yourself; leave it to the owner.
4. If you cannot complete the work, use `tasks.give_back` on that child with the same live `attempt` and
   a nonblank reason saying what remains. Stop working on it.
5. Run the child's checks. If they pass, publish the result and evidence with `tasks.finish` on the same
   child, naming the returned `attempt`. If the finish is uncertain, read that child back with `tasks.get`.
   Count it only if the done result matches your attempt and text. Never retry blindly: retry only if no
   result stands and you still hold the same live attempt under the same live parent. If in doubt, stop.
   After a confirmed finish, list again.

## Project leader: verify or switch

You remain accountable for aggregate verification. Read all children, not just the ready list. Check each
result against its brief, reconcile gaps and overlaps, then run the milestone checks on the combined work.
Only mark the milestone done when they pass.

To switch shape, stop new takes first (`tasks.revise` with `open_to_take: false` on outstanding children).
Account for all open work: let holders finish or give back their attempts, resolve forks and cancel obsolete
tasks on the old board. Keep completed results. Only then put the remaining work on a fresh parent task under
the new shape, with its own checks. Do not change the old team's shape in place.
