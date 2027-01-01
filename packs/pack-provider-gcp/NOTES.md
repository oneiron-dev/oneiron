# pack-provider-gcp: notes

State: every entry is built and proved against loopback stand-ins. No request of this pack has reached Google yet.

- No row of a box is kept here. What was asked and not told yet has a row, so that the word on it finds what it was
  about.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- This pack and `rented.gce` of `pack-rented-machine-providers` stand side by side: the labels differ
  (`oneiron-lease` here, `oneiron-key` there), so neither takes up a machine of the other.
- Nothing here can link a project to a billing account: no such request is in the table.
- The cost messages of Pub/Sub are taken by the job `provider.gcp.collect`, never by the meter: a pull changes what
  the next one gives, so it is no read.
- Moments (RFC 3339) are read and written by `forms_compute::kit::moment`: this crate needs no clock crate of its own.
- The id of a thing is `<zone>.<name>`; its incarnation is Google's number, which an Operation calls `targetId`. The name
  is the create's own label, so a second machine of the key cannot stand in the zone.
- `requestId` is a UUID made from the create's key, or from the id of an end. The header `Idempotency-Key` is the host's
  and Google does not read it.
- A create that Google refuses at once (403 `quotaExceeded`, 409 `alreadyExists`) reaches the pack as `gate.send_failed`,
  with no status (RP-1): the word is `NotConfirmed`. `look_up` then asks for the operation of that `requestId`. A whole
  list without it, ten minutes after the act, for a request the core has finished with, is `NeverCreated`. An untold
  one stays in doubt: it may leave later.
- An end that did not arrive is not sent again by the core, though it could be. The machine is then seen standing, and the
  scheduler's next end has another id.
- The job and the core's word on a pull run in the vault's own place, so the rows of the pulls and of the figures stand
  there. The account's row stays in the account's place.
- Each cost message is its budget's whole month so far. The one published last counts, and two are never added up. A
  message that does not read is acknowledged, so that it does not come back for ever, and leaves a doubt that stops what
  is new until a later one reads.
- `cash` is `Impossible` for the free trial alone: Google charges it nothing until its owner upgrades it. For an upgraded
  account no answer says what follows the end of the credit, so it is `Unknown`, and the scheduler draws on it only as far
  as it allows that. An uncovered cost is `Possible`.
- To check at the first live use: that `targetId` works as a filter of `aggregated/operations`; the exact
  `operationType` of a preemption and of the end of `maxRunDuration` (read here as holding `preempted` and `delete`); that
  three families and eight vCPUs are still what the trial allows.
