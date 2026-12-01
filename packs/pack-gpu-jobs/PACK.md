# GPU jobs

This pack decides which machine runs a work order, and when.

- Pin a workload once (`gpu.workload.pin`): what runs, what it asks of a machine, the outputs it names. A pin is
  kept under its digest and is never changed; `gpu.workload.withdraw` stops new orders of it.
- Place an order (`gpu.order.place`): a pinned workload, a request (threads, memory, disk, devices, a named tool),
  an optional cutoff, limits and wishes. A workload that opens a network is placed with `gpu.order.place_open`,
  which asks first.
- Read why an order waits (`gpu.order.read`): its state lists every reason, each a word of this pack, with the
  machine it is about and the earliest moment it could clear.
- Cancel an order (`gpu.order.cancel`): an open order is closed; a running attempt is stopped.
- Read what came home (`gpu.output.read`): the outputs an attempt declared, each with its length and hash.

An order holds no device and no money while it waits. A machine runs work only when its own row
`gpu.machine.execution` says `on`. A rented box is asked for only under an account that
`gpu.rent.accounts` names, and only from a line that can pay the quote.
