# The lane economy (`lane`)

A lane is a project where the Owner set `lane.allowance` (seconds of compute a period) and `lane.period`. This pack
says who may take the next claim on the lane's compute and for how many seconds: it divides a period's allowance
among the seated families, and it says what an arm (one experiment) must show to earn its next rung.

- Read the lane with `lane.get`; `lane.preview` shows the next period's division and writes nothing.
- The body of another pack asks the port `lane.share_used` what part of its allowance the lane of a project has used in
  its running period. It names the place and hands in when work ran there, for this pack keeps no run yet; the period and
  the allowance are this pack's own. Where no allowance is set, that is the answer. `gpu.loop.place` serves the waiting
  orders by it.
- A lead seats a family with `lane.family.seat` and admits an arm with `lane.arm.admit`: the arm's contract is
  fixed there. The arm's runner states the chance that a rung passes with `lane.arm.forecast`, before any claim.
- The lead's verdict on a rung is one write: `lane.arm.kill`, `lane.arm.hold`, `lane.arm.invalid` or
  `lane.arm.promote`. A promote waits for an independent reviewer's `lane.review.settle`.
- `lane.forecast.score` gives each runner model's Brier score and calibration bins.
- An order with no claim that could land on an offer `lane.managed_offers` at the vault holds is skipped
  (`lane.offer_managed`); where the core cannot read that list, every such order is skipped (`lane.managed_offers_not_read`).
  The take-back: the Owner removes the offer from `lane.managed_offers` at the vault, then from the lane's `lane.offers`.
