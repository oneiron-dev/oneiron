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
- NOT PASSED, a create that leaves in time or never (COMPUTE-N4, with G103). The last moment of a create
  (`min(offer.expires, offer.latest_accept)`) and of an end (`not_after`) is checked before anything is journalled and
  stands on the request's row. The core does not know it: an intent that was queued may leave later, and this pack cannot
  stop it. So past that moment an untold request is `compute.in_doubt`, and never "not sent". An operation that is awaited
  (`PortOperation.awaited`) has such a bound, but the act would then stand open while Google answers, and the create of the
  port is not declared so. The host's admission has an `absolute_end` of its own on the money: it does not stop the send.
- The question after a create asks for the instances of this name and both labels in the account's own project, so Google
  compares the key, the tag and the project. The reader takes a whole listing of exactly one and nothing else for a proof.
- A create that Google refuses at once (403 `quotaExceeded`, 409 `alreadyExists`) reaches the pack as `gate.send_failed`,
  with no status (RP-1): the word is `NotConfirmed`. `look_up` then asks for the operation of that `requestId`. A list
  without it proves nothing, however late: `NeverCreated` is said only when the core says that the request never left.
- An end that did not arrive is not sent again by the core, though it could be. The machine is then seen standing, and the
  scheduler's next end has another id.
- The job and the core's word on a pull run in the vault's own place, so the rows of the pulls and of the figures stand
  there. The account's row stays in the account's place.
- Each cost message is its budget's whole month so far. The one published last counts, and two are never added up; of two
  of one moment the dearer counts. A figure goes to the account of the project and the billing account its message names,
  whoever pulled it. A message that names an account and does not read is acknowledged, so that it does not come back for
  ever, and leaves a doubt that stops what is new until a later one reads. One of a billing account nobody enrolled is not
  acknowledged, and one that names none leaves the doubt and is not acknowledged either.
- The meter claims no moment up to which the charges are final (`through` is 0): when a message was published says nothing
  of the charges that are not in it. It names no grant and nothing that is left: a budget's amount is neither.
- The cursor of a page names the account, the period and what held of the billing when the reading began. When that
  changed, the page tells what holds now, is not whole, and none follows: the next reading begins anew.
- `cash` is never `Impossible`: a trial may have been upgraded under the same id, and no answer of Google's says so. It is
  `Unknown`, and `Possible` with an uncovered cost; the scheduler draws on it only as far as it allows that.
- A pairing link in an ask is refused: the row of a journalled request would keep it. It can go once the host places it from
  a handle of the custody, as it does a login.
- A machine is taken for a create's own by its place, number and both labels, and by the effect its create was paid under.
- To check at the first live use: that `targetId` works as a filter of `aggregated/operations`; the exact
  `operationType` of a preemption and of the end of `maxRunDuration` (read here as holding `preempted` and `delete`); that
  three families and eight vCPUs are still what the trial allows.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test, see it red, undo the break, see it green. Each break below was made once on 2027-01-03 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: The free trial pays for a class only in a region where the Owner checked that it does. Guard: `tests/gate/main.rs::quotes::the_free_trial_is_refused_devices_and_spot_before_anything_is_asked`. Break: in `src/guard.rs`, `trial_pays`, `one.threads <= TRIAL_VCPUS && one.trial_covers` becomes `one.threads <= TRIAL_VCPUS`.
- **cash leaves**: A create leaves only for an offer whose facts and maximum are the price of its class as it is listed now. Guard: `tests/gate/main.rs::boxes::a_changed_offer_an_old_one_and_a_strange_key_make_nothing`. Break: in `src/body/up.rs`, `still_offered`, `now == (offer.facts.clone(), offer.maximum)` becomes `true`.
- **read/write beyond grant**: The entries of the port, the reads too, answer the scheduler's pack alone. Guard: `tests/gate/main.rs::accounts::another_pack_is_answered_nothing`. Break: in `src/guard.rs`, `from_the_scheduler`, `core.calling_pack() == Some(PACK_COMPUTE)` becomes `true`.
- **sole-copy data lost**: An end leaves only for the machine or the disk whose place, number and both labels are the held ones. Guard: `tests/gate/main.rs::boxes::a_machine_is_stopped_and_deleted_and_its_time_is_googles_own`. Break: in `src/wire.rs`, `is_it`, `seen(far, shown) == Some((held.id.clone(), held.incarnation.clone(), tags))` becomes `seen(far, shown).is_some()`.
- **secret leaves**: An ask that carries a live pairing link is refused before anything is written. Guard: `tests/gate/main.rs::boxes::no_row_of_a_waiting_create_holds_a_secret`. Break: in `src/body/up.rs`, `up`, `!ask.link.is_empty()` becomes `false`.
