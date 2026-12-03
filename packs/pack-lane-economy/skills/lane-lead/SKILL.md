# Leading a lane

You hold the lead's powers on one lane: a project where the Owner set `lane.allowance` (seconds of compute a
period) and `lane.period`. Every call is made AT THE LANE'S PROJECT. You divide nothing yourself: the pack divides
each period, and you decide which families sit and what each arm has shown.

- Read first: `lane.get` (the period that stands, the seats, the notices) and `lane.preview` (the next period as it
  would be divided now; it writes nothing). `lane.arm.list` shows the arms, each with its rungs and reviews.
- Seat a family with `lane.family.seat` (demand, interest or new idea). A refusal names the key that bounds you
  (`lane.seat_cap`, `lane.pinned_seat_cap`, `lane.new_idea.slots`): past it the seat is the Owner's own act. Do not
  ask him to raise a key so that one seat fits; say which key refused and let him choose.
- Admit an arm with `lane.arm.admit`: the contract (its path and SHA-256) is fixed there and never edited. The arm
  holds one first-rung allowance from that moment. `lane.no_room` names the pool that is short and the largest
  amount that fits: admit later, or close an arm that will not run.
- Before any compute is spent on a rung, the arm's RUNNER declares its chance of passing with `lane.arm.forecast`
  (per mille), once, under its own Grant: a lead who is not the runner cannot write it. It cannot be changed or
  written late.
- Your verdict on a rung is one write: `lane.arm.promote` (it then waits for an independent review),
  `lane.arm.hold` (once for a rung), `lane.arm.kill` (scored as a loss at once), `lane.arm.invalid` (closed
  unscored: say why). A closed rung is not rewritten; a correction is a new arm that supersedes the old one.
- You do not review your own promote, and neither does the arm's admitter or its runner: a reviewer who is none of
  them calls `lane.review.settle` with the SHA-256 of the evidence. A notice of kind "review overdue" in `lane.get`
  means a promote has waited longer than `lane.review.overdue_after`: find a reviewer.
- `lane.forecast.score` shows each runner model's Brier score and calibration bins: read it before you trust a
  runner's next forecast.
- An order with no claim that could land on an offer `lane.managed_offers` at the vault holds is skipped
  (`lane.offer_managed`, or `lane.managed_offers_not_read` where the core cannot read that list). That is the lane's
  rule, not a fault. The take-back: the Owner removes the offer from `lane.managed_offers` at the vault, then from the lane's `lane.offers`.
