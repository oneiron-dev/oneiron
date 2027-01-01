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
- The cap on volumes counts each at the most it was seen at or may grow to, what was asked for and is not seen yet, and
  16 GiB for what others wrote since. The app checks the cap once more, in the one container that makes boxes.
- Cash and automatic top-up are `Unknown`: Modal shows neither its usage limit nor a card. Of a credit given once, what
  is left is unknown too: Modal says what was used, and not what earlier months drew.
- The control app costs: at most 92 seconds of its container for a call, 0.13 cents at the shipped tariff. The meter
  page has no field for it (COMPUTE-N3). It stands in the posting `beside/...` with everything else no lease pays for,
  and nothing is offered when a call may cost more than 0.2 cents.

The control app:

- Its digest is BLAKE3, the one the core writes a declared file by, so the pack compares with its own declaration. One
  changed byte of the file is another version of the pack and a new deploy to every workspace.
- It keeps what it was asked in a Modal Dict, before it asks Modal. An entry that nobody reads or writes for 7 days
  goes away. A box lives for a day at most, and the meter reads the entries; where nobody reads a workspace for a week
  the app forgets its scratch volumes, and then no longer deletes them.
- The shipped tariff is Modal's price page of 2 Jan 2027, where a sandbox costs three times the base rate. That the
  factor holds for accelerators too is the dearer reading of the page.

Read in Modal's documentation and its client 1.7.1 on 2 Jan 2027, and not proved by a recorded answer:

- At a workspace's usage limit the client raises `ResourceExhaustedError`, which the app answers as `usage_limit`. The
  client may raise it for another lack too; either way nothing was made.
- The tags of a sandbox are taken to show in the billing report. The documentation speaks of the tags of apps alone. If
  they do not show, each lease reads as 0 dollars and its cost stands in `beside/...`. So a charge of nothing is never
  final. This has to be tried first.
- Modal certifies no moment until which a report is complete. `through` is the hour before the last whole hour.
- What becomes of running sandboxes at the budget is not written down. Nothing here counts on their end.

To run the app's file through Python's compiler: `python3 -I -m py_compile ctl/oneiron_ctl.py`.
