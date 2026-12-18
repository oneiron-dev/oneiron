# rented.nebius

A `gpu.rent` spot filler for the isolated adapter at `nebius.example`. No credentials,
pairing or ingress. The Owner must set `policy`; the empty default authorizes nothing.
`max_open` and `max_new` limit open bookings and starts at one instant across the door.

The all-in v1 quote binds the request, selected catalogue entry, provider guarantees,
unit prices, durations, rounding and closing reserve. The bid is a ceiling, not an
estimate of the next spot price. A price above the bid waits. The offerer takes Line
authority for each paid act. The first create includes policy, compute and disk.

A rent key owns one booking, one disk and one absolute compute end. Each new start
consumes a distinct confirmed provider loss and only the remaining GPU time. An
unknown effect is looked up by its original Gate identity, never replaced on silence.
Use `rented.nebius.statement` with the account and key for the reserved and invoiced
cents, GPU clock, disk end and unresolved retention. A missing invoice is not zero.

Run Down to stop compute and recheck disappearance. It releases only verified disks.
On failed return run it within the final fetch window: each extension must fit a new
reservation from the old end. If unresolved, recover the retained copy with the
operator. An expired provider stop must be non-destructive.
