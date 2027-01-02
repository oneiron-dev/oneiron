# dispatch

Starts a bound child run for a saved, enabled, admitted agent definition (`dispatch.spawn`), drives
its queued tries (`dispatch.step`), records idempotent wakes (`dispatch.wake`), gives an agent the
wakes that wait for it (`dispatch.inbox`), and lets a held task's current holder advance its own
configured seat one try at a time (`dispatch.advance`) through the `dispatch.seat` port.

- `dispatch.spawn` selects a saved definition version via `agentdef.get`, verifies its admitted
  resident via `agentdef.made_from`, resolves its seat (using `agentdef.seat_of` when the version
  names no explicit seat), binds repeat keys to their exact launch terms, and enqueues work of
  kind `dispatch.step`.
- With no `definition`, `dispatch.spawn` starts the caller's own exact admitted resident once more: the version and the
  seat its run is bound to, or what `agentdef.seat_of` says of a caller that is in no run. Nobody is admitted, and no
  Grant is made. `kind` is a free name; it is `solo` where none is said.
- What such a fork is told is chosen in this order: a `one_shot` change, which names its own base; `template`, a saved
  definition by name; the Setting `tasks.fork_template` for the kind; the same key among the dials of the caller's
  definition; its own. A Setting or dial naming a definition nobody saved stops no spawn: the caller's own is started. A
  `definition` beside fork options is the resident that is started, and neither the Setting nor the dial is asked.
- `context`, beside any of these, changes the view of the context board the child is given: whole blocks, or single
  fields of a block by its id. A field it leaves unsaid is what the chosen definition keeps of such changes, else what
  the caller's own applied view says, or with `pin` an exact version of a view. It chooses no definition and gives no
  power, and nothing that is saved or set later moves it. A child of the kind `function` is given no view, so there it
  changes nothing.
- A template and a base are content, never an admission. The child has the powers and places that the admission, the
  caller's run, the call's `narrowing` and the choice ALL leave. An empty list of powers is none. A list of connectors
  is what a run is offered, not what it may do: a call of a tool is judged as any call.
- A child of the kind `function` is served no row of Memory but its prompt and the versions it was made from, and so is
  every run under it. A pack's own plain rows are not Memory and are not covered by this.
- The choice is `agentdef.resolve` (`Select`), under the power of `agentdef.get`. Where agent-definitions has no such
  verb yet, a fork of its own starts and a role or a change is refused with `gate.no_such_verb`.
- The Gate reads the launch and agent-definitions' answer for itself and binds the kind, the versions and the digests to
  the child. The text of a change is stored once, in the Gate's `gate.run_fork`, and is erased with the prompt, a
  version, the caller or the agent. `dispatch.child` and the queue hold digests. `CoreCalls::fork_context` gives the
  record to `agentdef.resolve` and `agentdef.save` alone, for the child itself or for whoever launched it.
- The same launch under the same `id` is the child that was started, whatever the Setting, the dial or the template
  says by then. Other terms under that `id` are `dispatch.spawn_conflict`.
- `fork_spec`, beside any of these, says what kind of fork the child is: its archetype, what it hangs on, what it would
  like to run on, and how it settles. It gives no power, makes no task, and is handed to the seat with the child.
- `dispatch.forks.list` shows a being's forks here: those that have not ended, or all with `include_ended`, by archetype
  or anchor where one is named. The being reads its own, an Owner any, and anybody else needs `loop.steps`, as for an
  inbox. A fork is listed from the first claim of its lane or the first try of its child. Only a fork whose start or
  claim said a spec is listed, beside the lanes `Main` and `NamedGroup` somebody claimed.
- `dispatch.lane.claim` asks to drive one lane (a fork's, a child's, the main line, a named group) as `run_id` for
  `ttl_ms`, at least a second and at most an hour. The answer is a fence, or that another run drives it. An arrival
  while a run drives the lane leaves that run's fence good, and its `dispatch.lane.settle` answers `claim_due`. Each
  time a lane changes hands its `generation` goes up, and an earlier fence is refused `dispatch.lane_stale`. So is a
  fence from before a stop or of an earlier home. `dispatch.lane.renew` lengthens a claim that has not lapsed. Only
  the being itself and an Owner drive its lanes.
- `dispatch.fork.transition` parks a fork (with its native thread's reference and cursor), resumes it (`W1` goes on
  with what changed, `W2` goes on from a keyframe, `W3` starts a fresh session), folds it, opens it again, or stops
  whoever drives it. A claim of a folded fork opens it too.
- When the child of a fork ends, a fork that goes with its attempt ends: its row keeps where its streams are
  (`dispatch.exhaust`) and a takeaway of at most 4096 bytes, the stream labelled `.takeaway` or else the last text,
  never one that used a secret, and none once the prompt is not shown. Another fork sleeps. The parent's wake is a
  digest, a follow-up or a steer, as the spec says.
- `dispatch.step` is a CoreOnly work entry that hands each try to the resolved seat filler over
  `dispatch.seat.run` and advances or ends the work according to `SeatEnded`.
- `dispatch.wake` records a wake once per `(agent, cause)` in `dispatch.cursor` and starts nothing.
- `dispatch.inbox` is the one read of what waits for an agent: its wakes at this place, the oldest first, each with
  its cause (a turn of a room, a fact or a report of a task, the firing of a timer), its class, the row it stands on
  where that is not the cause's own (`from`: the task of a report), its moment and its place. Give no `cursor` at
  first, then each time the one of the last answer: what was given before is not given again, and what came since is.
  `size` is how many at the most. An agent reads its own inbox. Anybody else needs `loop.steps` at this place, the
  power that reads that agent's runs. Either is shown only the wakes whose cause they may read.
- `dispatch.exhaust` takes `agent`, `run` (the child id or the run returned by advance) and
  `landed` (one for the first settled try). For a try that left streams or unacknowledged wakes,
  it returns the streams with labels and secret flags, and the undone wake ids. The inbox's
  authorization rule applies. Stream bytes live in blobs, never in the cursor or replay answer.
- `dispatch.seat_info` takes `agent` and describes its configured seat. `dispatch.seat_note`
  forwards a `SeatNote` to that seat and reports whether it took the note. Both require the
  agent's key or the run-reading power, in addition to the power for the verb. These calls and
  `dispatch.advance` use `agentdef.seat_of`, with `loop` for an unbound agent.
- `dispatch.advance` lets the task's current holder advance its own woken run by one expected try
  after persisting a content-free single-use reservation in `dispatch.cursor` and handing over
  through the single `dispatch.seat.run` helper, refusing cut runs (`dispatch.child`), wrong
  actors, stale or ambiguous attempts, and unconfirmed replays.
- The Gate authenticates the definition reads, active pins, bound agent, seat route, and effective
  cut at commit and enforces blind single-submission isolation inside the seat fill.
