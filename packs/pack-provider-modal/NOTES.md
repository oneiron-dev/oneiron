# pack-provider-modal: notes

State: every entry is built. Nothing was ever deployed to Modal: the proofs run against a service on this machine, and
the control app was run against a stand-in for Modal's client.

The pack:

- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about, and so
  that a second ask with the same key makes no second request.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- A failed create is told without its status (RP-1). So the app writes down why it refused a key, and `look_up` reads
  that: it is a proof that nothing was made. That the app knows nothing of a key is none while the create may still
  arrive.
- The create carries `accept_by`, the offer's latest accept: the app makes nothing after it, so the box ends within the
  time it was priced to.
- `quote` and `up` read the version, the tariff and the meter each time. `down`, `look_up` and `meter` also work with
  an app of another version: what stands costs, and has to be seen and ended.
- The cap on volumes counts each at the most it was seen at or may grow to, what was asked for and is not confirmed, and
  16 GiB. The pack adds it up at the quote and at the create (`guard::volumes_fit`); the create carries the Owner's cap,
  the margin and what the vault waits for, and the app adds up the same with sizes it reads then (`check_cap`).
- What is held for a volume is let go when the app names the volume by Modal's id, or when it is proved that none was
  made: the create was refused or its box ended and no volume has the name, or it never arrived, is past `accept_by`
  and a whole reading lists no such volume. No other time lets it go.
- A scratch volume is the one Modal gave its id. The row of whose it is is written after the exclusive create of it, and
  the delete goes to the id. No volume of ours is mounted a second time: a box only ever gets the ones made with it.
- A size that can not be read, or not within 20 seconds, is no size: the page is not whole and no volume is made. In a
  workspace with more files than that time can list, no box with a volume is offered.
- `through` stays at the start of the period and no charge is settled: Modal certifies neither. So a hold waits for an
  invoice or for the Owner. The moment the report is cut off at is a field of its own, `report_end`.
- An account is let go when each create of it made nothing, its box is proved gone, or a box that is known to have stood
  is past the time Modal ends it at. A create that nobody confirmed keeps the account. Scratch volumes and charges that
  are still open do not: read and delete them first, or bind the workspace again, which gives the same account.
- Cash and automatic top-up are `Unknown`: Modal shows neither its usage limit nor a card. Of a credit given once, what
  is left is unknown too: Modal says what was used, and not what earlier months drew.
- The control app costs: at most 92 seconds of its container for a call, 0.13 cents at the shipped tariff, and nothing
  is offered when a call may cost more than 0.2 cents. Calls: `quote` 3, `up` 5, `down` 3, `look_up` 2, `meter` 2,
  `exec` 3, `exec_read` 3; `quote` and `up` with a volume one more for each create whose volumes are not confirmed; and
  the core's own look-ups of a request whose reply was lost. However often it is asked, it has one container: 5 cents an
  hour and 37.20 dollars in a month of 31 days at the most, which is more than a monthly credit of 30 dollars.
- THIS PACK RESERVES NONE OF THAT. No field carries it (COMPUTE-N3); it is seen afterwards in the posting `beside/...`,
  with everything else no lease pays for. Whoever polls has to hold it beside the leases before a workspace is enabled.

The control app:

- Its digest is BLAKE3, the one the core writes a declared file by, so the pack compares with its own declaration. One
  changed byte of the file is another version of the pack and a new deploy to every workspace.
- It keeps what it was asked in a Modal Dict, before it asks Modal. An entry that nobody reads or writes for 7 days
  goes away. A box lives for a day at most, and the meter reads the entries; where nobody reads a workspace for a week
  the app forgets its scratch volumes, and then no longer deletes them. What it held for volumes goes with them; the
  vault's own rows hold that too, and each create names it.
- Modal has no quota for a volume. The first process of a box with volumes adds up their files every second and ends,
  and the box with it, when one holds more than it was made for or can not be read. What is written between two looks is
  over the bound; the 16 GiB are for that, once for all boxes of the workspace. That nothing in a box can hold up that
  process, and how fast a box can write, was not tried at Modal.
- `exec` keeps the id of the process it started. `exec_read` asks Modal for that process and starts none; it keeps the
  end and up to 4 MiB of output. Modal forgets a process 600 seconds after its end: one that nobody read by then is
  `cannot_tell`.
- The shipped tariff is Modal's price page of 2 Jan 2027, where a sandbox costs three times the base rate. That the
  factor holds for accelerators too is the dearer reading of the page.

Read in Modal's documentation and its client 1.7.1 on 2 Jan 2027, and not proved by a recorded answer:

- At a workspace's usage limit the client raises `ResourceExhaustedError`, which the app answers as `usage_limit`. The
  client may raise it for another lack too; either way nothing was made.
- The tags of a sandbox are taken to show in the billing report. The documentation speaks of the tags of apps alone. If
  they do not show, each lease reads as 0 dollars and its cost stands in `beside/...`. So a charge of nothing is never
  final. This has to be tried first.
- Modal certifies no moment until which a report is complete.
- The names and arguments of every call the app makes stand in the client 1.7.1. The delete of a volume by its id is
  the client's own inner call (`_instance_delete`): its public one takes a name alone. Another client may not have it,
  and then no volume is deleted.
- What becomes of running sandboxes at the budget is not written down. Nothing here counts on their end.

To run the app's own tests, against a stand-in for Modal's client: `python3 -I -m unittest discover -s tests/ctl`. The
gate proofs run them too.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test, see it red, undo the break, see it green. Each break below was made once on 2027-01-03 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: The volumes of a workspace stay strictly under the cap: exactly the cap is over it. Guard: `tests::the_volume_cap_is_exclusive`. Break: in `src/guard.rs`, `volumes_fit`, `total < cap(owner_cap_bytes)` becomes `total <= cap(owner_cap_bytes)`.
- **cash leaves**: A create leaves only for the very offer this pack makes for the workload, at today's tariff. Guard: `tests/gate/main.rs::boxes::an_offer_that_is_not_exactly_this_packs_own_makes_nothing`. Break: in `src/body/up.rs`, `offered_size`, `(held && ours == asked).then_some(size)` becomes `held.then_some(size)`.
- **read/write beyond grant**: The entries of the port, the reads too, answer the scheduler's pack alone. Guard: `tests/gate/main.rs::workspaces::another_pack_another_account_and_another_enrolment_are_refused`. Break: in `src/guard.rs`, `from_the_scheduler`, `core.calling_pack() == Some(PACK_COMPUTE)` becomes `true`.
- **sole-copy data lost**: A scratch volume is deleted only when it carries this vault's tag and the id Modal gave the one that is held. Guard: `tests/gate/main.rs::volumes::a_volume_that_is_no_scratch_of_ours_is_never_deleted`. Break: in `src/body/down.rs`, `end_of_volume`, `one.vault_tag != bound.tag || one.incarnation != resource.incarnation` becomes `false`.
