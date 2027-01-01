# pack-provider-agent37: notes

State: every entry is built and proved against loopback stand-ins. No request of this pack has reached Agent37 yet.

- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about, and so that
  a second act with the same key is stopped here and never there.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- The host writes the `Idempotency-Key` header of every send itself: the act's id. A request whose own headers name it
  never leaves. So a create is known by its `name` and its labels, and no request here sets the
  header. Agent37 would keep such a key for 24 hours only in any case.
- CHANGED FROM THE DESIGN: it took `auto_delete_seconds` for an end that counts from the create (`ProviderHardEnd`).
  Agent37's page on creating an instance says that it counts only once the instance is asleep or stopped, from 3,600
  seconds up. An instance that is kept busy is never ended by it. The termination here is `IdleStopPlusArmedGuard`,
  which the design does not let cash use.
- `type: vm` has a kernel of its own, in Agent37's words; the page does not say `microVM`. Until that is proved
  (VERIFY-B-1) both types are offered as `Container`.
- `exec` and `exec_read` are not filled: a command's output comes in the answer of its POST alone, and a read must be a
  read. The request (`wire::exec`), its class and the login of the second host are ready, and the tests send it from a
  pack of their own to prove where the key goes.
- The question after a create with no reply is the whole list: `GET /v1/instances/<id>` needs an id nobody has yet, and no
  filter by name or label is known. The reader of that answer is not told which create it reads for (COMPUTE-N5), so no
  list is a proof to it, a list of one neither: the money stays held as unknown, and the core tells the pack nothing.
  `look_up` knows the create: it finds the instance by both labels, and the scheduler settles by that.
- A create Agent37 refuses at once (402, 422) reaches the pack as `gate.send_failed`, with no status (RP-1): the word is
  `NotConfirmed`. A list without it proves nothing, however late: `NeverCreated` is said only when the core says that the
  request never left. `Gone` is said on a 404 for the instance's own id alone.
- The id a create was answered with stands on its request's row. Where labels are not shown that id alone makes an instance
  ours; a name never does, for anybody may give it.
- NOT PASSED, a create that leaves in time or never (COMPUTE-N4, with G103). The last moment of a create
  (`min(offer.expires, offer.latest_accept)`) and of an end (`not_after`) is checked before anything is journalled and
  stands on the request's row. The core does not know it: an intent that was queued may leave later, and this pack cannot
  stop it. So past that moment an untold request is `compute.in_doubt`, and never "not sent".
- What is left in the wallet must be known and cover the offer's maximum, at the quote and at the create. What other boxes
  may still cost is not taken off here: the issuer of the money holds for them.
- An offer's last moment (`ends_at`) holds the start, the run and the 75 minutes of the end, the same as its maximum.
- A stop is refused (`compute.unsupported`): no request that only stops an instance is known.
- The meter claims no moment up to which the balance is final (`through` is 0), and posts no charge: Agent37 names neither.
- To check at the first live use, each read on the safe side until then:
  - whether `labels` are taken and shown. Where they are not, a create whose reply was lost stays in doubt;
  - whether a GET of an id that was only just answered may say 404;
  - the words of `status`. An unknown one counts as awake, and its state is in doubt;
  - whether a list has more pages, and how they are asked for (`has_more`, `next_cursor`, `next_page` make it not whole);
  - GB or GiB: one GB is taken for 1,024 MiB, when the size is asked for and when it is priced;
  - whether the factor of a `vm` covers its memory too, and what an instance costs asleep (it is held for as awake);
  - the fields of `GET /v1/usage`: it is kept by its digest and nothing is read out of it;
  - what counts as idle, and so whether a job that runs with nobody attached is put to sleep;
  - the name of the region (`us`) and the template taken when none is named.
