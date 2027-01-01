# pack-provider-agent37: notes

State: the declaration, the names and the table of requests are pinned; every body answers `provider.agent37.not_built`.

- No row of a box is kept here. What was asked and not told yet has a row, so that the word on it finds what it was
  about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- CHANGED FROM THE DESIGN: it took `auto_delete_seconds` for an end that counts from the create (`ProviderHardEnd`).
  Agent37's page on creating an instance says that it counts only once the instance is asleep or stopped, from 3,600
  seconds up. An instance that is kept busy is never ended by it. The termination here is `IdleStopPlusArmedGuard`,
  which the design does not let cash use.
- `type: vm` has a kernel of its own, in Agent37's words; the page does not say `microVM`. Until that is proved
  (VERIFY-B-1) both types are offered as `Container`.
- `exec` and `exec_read` are not filled: a command's output comes in the answer of its POST alone, and a read must
  be a read.
- The same `Idempotency-Key` gives the same instance for 24 hours only, and is free again once that instance is
  deleted: a create is never sent again on the strength of it.
- The host writes the `Idempotency-Key` header of every send itself: the act's id. A request whose own headers name it
  does not leave. So a create is known there by its act, and by the name that the create's key gives it; a second act
  with the same key is stopped here, by the request's row, and never there.
