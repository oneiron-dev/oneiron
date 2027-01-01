# Notes: `pack-agent-dispatch`

## Scope landed

- Minimal usable child dispatcher (`dispatch`):
  - Verbs: `dispatch.spawn` (`REVERSIBLE_WORK`, `PlaceFrom::Call`) and CoreOnly work entry
    `dispatch.step` (`STANDING_GRANT_WORK`, calling `dispatch.seat.run`).
  - Port offered: `dispatch.seat` (`describe`, `run`, `note`). Its forms, and those of a start and a
    wake, stand in `packs/forms-dispatch`, written once.
  - Private storage: `dispatch.child` plain table holding references only (no instruction or case
    text).
- The inbox (row a-launcher-starts-a-fork-from-the-vaults-books): `dispatch.inbox`, the one read of what waits for an
  agent, over the wakes that `dispatch.cursor` keeps. A second list of them is not made: what waits for a person and
  what a timer brought are read here too.
  - Who reads: the agent's own key; anybody else by `loop.steps`, the read of an agent's runs, asked for as the caller
    (`CoreCalls::read_as_viewer`). Where no pack `loop` is installed the agent alone reads its inbox.
  - The cursor is the reader's, and one mark for each machine that recorded a wake: a wake of another machine arrives
    later than its moment, and one mark for all would pass over it. A wake that does not decode refuses the page
    (`dispatch.unreadable`): passed over, it would be missed for good.
  - A page costs the agent's own wakes, not the place's history (row the-inbox-page-reads-one-agents-wakes-by-an-index).
    The keys of the wakes are fingerprints, so the page reads by the index of the wakes by agent (`WAKES_BY_AGENT` in
    `src/body/wake.rs`, named by `CompiledBody::row_indexes`), not by a window, which would drop an old wake nobody
    took. The Store keeps it in memory only, made at the open from the rows it holds (the wakes kept before it too) and
    kept by every commit; a row that reads as no row of `dispatch.cursor` is filed under a key every page reads, so it
    still refuses the page. Where a view keeps no such index, the page scans every row as before. An agent's TAKEN
    wakes still cost its page: the index has no cursor in it.
- The forks of a being (`dispatch.fork`, `src/body/lanes.rs`): one row a lane, keyed by the principal and the lane.
  - A body is told no id of its vault, so the pack keys every fork by `forms_dispatch::this_vault()`. A caller may name
    an id of its own: with a spec the lane it means is found and the fence answers the kept one.
  - A claim is one write that expects the version it read. Nobody waits: a lane another run drives answers `Queued`.
  - `dispatch.spawn` writes no row of `dispatch.fork`: the Gate takes one row from a start, the child's. The first try
    of the child writes it. A start with a spec (the tags 6 and 7) needs a Gate that reads them (`run_cut/forks.rs`
    and `run_cut/spawn.rs` of core-gate); until then it is refused `gate.run_narrowed`, and a claim of the child's lane
    with the spec before a plain start gives the same fork.
  - A spec is what a seat is asked for. Dispatch hands it on and does not check what the seat ran on.
  - A row is erased with its principal. A takeaway is not taken back when the prompt is erased later, as the streams of
    `dispatch.exhaust` are not.
- The Grant the pack asks for itself names `codemode.view` (row a-leg-is-any-read-a-step-is-a-program):
  the window of a run is asked for by the agent, this pack and `loop`, and a plan of recall's that
  holds a program runs it as all three. An update that asks for one more power waits for the Owner's
  yes. While this pack does not hold it, the effort's own plan answers the window's recall and the
  reply names `grant.missing_power`. The read of another pack, named in such a plan, needs that
  pack's power here too: the Grant names none, and the Owner gives it.
- Gate integration:
  - `core-gate/src/call/run_cut/spawn.rs` (`bind_spawn`) captures and re-verifies authenticated
    `agentdef.{get,made_from,seat_of}` reads, pins, served revisions, actor chain, live agent
    standing, seat filler route, and repeat bindings before opening the child's `RunCutRecord`
    and `CarrySession`.
  - `core-gate/src/call/nested/seat.rs` isolates the immediate verified `dispatch.seat.run` fill
    to blind single-submission forwarding with incarnation- and logical-step-bound slots.
- Production `pack-agent-loop` accepts a host-installed pure local step source used only inside a
  live Gate-proved `dispatch.seat.run` fill, leaving its declaration, pin, and unbound path
  unchanged.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 (the inbox's on 2026-12-24) in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: Only the task's current holder can advance its run through dispatch.advance. Guard: `tests::hold_defect_unit_tests::only_the_tasks_current_holder_can_advance_its_run`. Break: in `src/body/advance.rs`, `run_advance_task`, `if seen.holder != Some(actor_id) {` becomes `if false && seen.holder != Some(actor_id) {`.
- **read/write beyond grant**: An agent's inbox is read with its own key, else only by a holder of the power that reads its runs. Guard: `tests/a_launcher_starts_a_fork_from_the_books.rs::an_agents_key_cannot_read_another_agents_inbox_without_the_power` (in `host-home`). Break: in `src/body/inbox.rs`, `may_read`, `if cx.actor.person_id() == Some(agent) {` becomes `if cx.actor.person_id().is_some() {`.
