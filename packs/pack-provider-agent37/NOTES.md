# pack-provider-agent37: notes

State: every entry is built and proved against loopback stand-ins. No request of this pack has reached Agent37 yet.

- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about, and so that
  a second act with the same key is stopped here and never there.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- The host writes the `Idempotency-Key` header of every send itself: the act's id. A request whose own headers name it
  never leaves. So a create is known by its `name`, the label of its key (`oneiron-lease`), and no request here sets the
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
- The question after a create with no reply is the whole list: `GET /v1/instances/<id>` needs an id nobody has yet. The
  core takes the list for the answer, and the outcome entry finds the instance in it by name. A list that does not show it is
  `NotConfirmed`, never `Sent`.
- A create Agent37 refuses at once (402, 422) reaches the pack as `gate.send_failed`, with no status (RP-1): the word is
  `NotConfirmed`. A whole list without it, ten minutes after the act, is `NeverCreated`. An hour after the act it is `Gone`
  with no time billed: an instance that was made could have slept and been deleted by then.
- A stop is refused (`compute.unsupported`): no request that only stops an instance is known.
- The meter claims no moment up to which the balance is final (`through` is 0), and posts no charge: Agent37 names neither.
- To check at the first live use, each read on the safe side until then:
  - whether `labels` are taken and shown. Where they are not shown, the name alone tells an instance;
  - the words of `status`. An unknown one counts as awake, and its state is in doubt;
  - whether a list has more pages, and how they are asked for (`has_more`, `next_cursor`, `next_page` make it not whole);
  - GB or GiB: one GB is taken for 1,024 MiB, when the size is asked for and when it is priced;
  - whether the factor of a `vm` covers its memory too, and what an instance costs asleep (it is held for as awake);
  - the fields of `GET /v1/usage`: it is kept by its digest and nothing is read out of it;
  - what counts as idle, and so whether a job that runs with nobody attached is put to sleep;
  - the name of the region (`us`) and the template taken when none is named.
