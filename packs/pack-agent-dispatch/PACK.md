# dispatch

Starts a bound child run for a saved, enabled, admitted agent definition (`dispatch.spawn`) and
drives its queued tries (`dispatch.step`) through the `dispatch.seat` port.

- `dispatch.spawn` selects a saved definition version via `agentdef.get`, verifies its admitted
  resident via `agentdef.made_from`, resolves its seat (using `agentdef.seat_of` when the version
  names no explicit seat), binds repeat keys to their exact launch terms, and enqueues work of
  kind `dispatch.step`.
- `dispatch.step` is a CoreOnly work entry that hands each try to the resolved seat filler over
  `dispatch.seat.run` and advances or ends the work according to `SeatEnded`.
- The Gate authenticates the definition reads, active pins, bound agent, seat route, and effective
  cut at commit and enforces blind single-submission isolation inside the seat fill.
