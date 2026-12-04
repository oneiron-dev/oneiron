# seatattach: a harness outside the vault, attached as one agent

A person who holds an agent attaches a harness (their own coding tool, another agent program) on one machine with
`seatattach.attach { agent, harness }`. The harness reaches the vault through the host's MCP door and calls:

- `seatattach.wakes.take { agent, cursor }`: the ids of the wakes of the try the dispatcher handed this seat, oldest
  first, at most `seatattach.wakes.page` at a time; read on with the cursor it answers. Before a try is handed:
  nothing. A take is a read the vault records: each one renews the lease, so a take that returns nothing is the
  harness's keep-alive.
- `seatattach.wakes.ack { agent, run, wakes }`: the wakes taken, by id. A repeat marks nothing. Before the result
  every ack renews the lease; after it an ack changes nothing.
- `seatattach.result { agent, run, end, streams }`: how the try ended and what it left (each stream's mark is kept,
  no byte). A repeat changes nothing.
- `seatattach.detach { agent }`: the attachment ends; a carried try ends at once as "seat gone" (or with the end the
  harness handed), and an attach may follow at once. The ended try does not come back; the task stays.

A carried try whose harness makes no take, ack or result for `seatattach.lease_ms` ends as "seat gone" at the
dispatcher's next try.
Today the harness's calls are the attaching person's own: a harness's calls of other verbs as the agent wait for
the core (G34), and so does the proof that a connection is the agent's (SEAT-1).
