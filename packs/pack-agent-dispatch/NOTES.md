# Notes: `pack-agent-dispatch`

## Scope landed

- Minimal usable child dispatcher (`dispatch`):
  - Verbs: `dispatch.spawn` (`REVERSIBLE_WORK`, `PlaceFrom::Call`) and CoreOnly work entry
    `dispatch.step` (`STANDING_GRANT_WORK`, calling `dispatch.seat.run`).
  - Port offered: `dispatch.seat` (`describe`, `run`, `note`). Its forms, and those of a start and a
    wake, stand in `packs/forms-dispatch`, written once.
  - Private storage: `dispatch.child` plain table holding references only (no instruction or case
    text).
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
