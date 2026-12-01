# trust: the trusted contact

A person names one contact who may be told, in a crisis, that the person is having a hard time, and nothing else:
one fixed line in the contact's language, no transcript, no quote, no topic.

- `trust.name` (at your own place): name a contact and the thread the two of you agreed (a `channels.thread` row).
  Naming again is the next version; the contact must accept it again.
- `trust.accept`: the contact accepts that exact version and says they are an adult.
- `trust.end`: either party ends the relation; a staged notice is then withdrawn and nothing leaves.
- `trust.list`: your own relations.
- `trust.propose`: an agent with the person asks the policy (`egress.judge`) to judge one message. It hands in no
  verdict: a notice rests only on a route to help that the policy committed (`egress.help`).
- A notice is the pack's own act on a heard `egress.help` row. The Gate asks the person first, unless the person gave
  this pack the Grant "just tell" and the tier is imminent. Exactly one send goes through `channels.send` for each
  notice; an outcome that is not proved is looked up, never sent again blindly.
