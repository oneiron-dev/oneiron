# phone: a phone line of the vault

An agent of the vault has a number; someone outside rings it and the agent answers. Each call is one row
(`phone.call`): the number rung, the caller's number as the bridge read it, its state (rang, answered, missed,
ended) and whether it was reviewed.

- `phone.arrive`: the bridge reports a call that rings or ends. The same report twice is one call; the same call
  with other content is refused. With `phone.line.on` off the call is `missed` (`phone.line_off`) and still listed.
- `phone.answer`: the line's agent answers a call that rings; `voice.session` starts with the caller as the run's
  audience. What the caller may be told is `phone.reach` (default: the caller's own history with this line).
- `phone.review`: mark a call reviewed, or not reviewed again. `phone.read`: the calls of a line.
- `phone.line.on` and `phone.reach` are risky: only the Owner changes them. A recording is announced to the caller
  while `phone.recording` is on (a default with its reason: the caller is told before anything is kept).
- A number is rented: while the core cannot make the hold for the rent, no number is made (`phone.rent_has_no_hold`).
