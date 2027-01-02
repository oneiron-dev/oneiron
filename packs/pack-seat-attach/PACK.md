# seatattach: a harness outside the vault, attached as one agent

A person who holds an agent attaches a harness (their own coding tool, another agent program) on one machine with
`seatattach.attach { agent, harness }`. The harness reaches the vault through the host's MCP door and calls:

- `seatattach.wakes.take { agent, cursor }`: the ids of the wakes of the try the dispatcher handed this seat, oldest
  first, at most `seatattach.wakes.page` at a time; read on with the cursor it answers. Before a try is handed:
  nothing. A plain read: it keeps no lease and leaves no row, so a harness may poll it while idle. Where the try is a
  fork whose start said what kind it is, `fork_spec` says it, with the model and the effort it would like.
- `seatattach.alive { agent, run }`: the keep-alive WHILE THE HARNESS WORKS ON A TRY. The vault records each one; it
  is answered while that try is carried here (refused `seatattach.not_this_try` otherwise, and a refused call leaves
  no row). Its answer says whether the try's result has landed, and shows the run's deadline (`wrap_at`) when the run
  has one: past it an `alive` renews nothing. Only a job's wake carries a deadline. An ordinary run's try is kept
  alive as long as its harness calls in; the dispatcher's own give-up ends the rest.
- `seatattach.wakes.ack { agent, run, wakes }`: the wakes taken, by id. A repeat marks nothing. Before the result
  every ack renews the lease; after it an ack changes nothing.
- `seatattach.result { agent, run, end, streams }`: how the try ended and what it left (each stream's mark is kept,
  no byte). A repeat changes nothing.
- `seatattach.cancel { agent, run, reason }`: the try is stopped. It ends at once with `seatattach.cancelled`, which the
  dispatcher hears at its next try, and its `stop_rev` goes to 1. The harness's next `alive` says so, and then it stops
  the program that works on the try. A try that ended already keeps its end; a repeat changes nothing. The agent, its
  attacher and an Owner may cancel.
- `seatattach.detach { agent }`: the attachment ends; a carried try ends at once as "seat gone" (or with the end the
  harness handed), and an attach may follow at once. The ended try does not come back; the task stays.

A carried try whose harness makes no recorded `alive`, no ack and no result for `seatattach.lease_ms`, or whose run
passes its own end (`wrap_at`) with no result, ends as "seat gone" at the dispatcher's next try. Until that try, an
ack and a result still land, whether the lease lapsed or the deadline passed. A try that ended here before the
dispatcher heard it (a detach, or a try of another run) is answered with its kept end at its run's next try. A run
that ended once on this seat is never carried again, and no end is dropped. Where the Setting `seatattach.ended_kept`
is set (it is not by default) and that many ends wait unheard (the carried try counted), a new run is given back
(`GaveBack`) until the dispatcher hears one.

THE HARNESS'S DUTY. A harness that calls as the agent sees, in the answer of its own ack or result call, whether the
vault did it at once or HELD it for the Owner's yes (an agent's one-way write asks the Owner when he is silent). A
held call has not reached the try, and nothing in this pack can see it. So the harness keeps calling
`seatattach.alive` until its result is answered (done, or `alive` says `result: true`); only then may it stop. A
harness that stops earlier loses the try as "seat gone" one lease later, and its late result is refused
`seatattach.not_this_try`.

Today the harness's calls are the attaching person's own: a harness's calls of other verbs as the agent wait for
the core (G34), and so does the proof that a connection is the agent's (SEAT-1).
