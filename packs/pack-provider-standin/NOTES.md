# pack-provider-standin: notes

State: every entry is built. It is the provider the scheduler is proved against, and the pattern of the real ones.

- TEST ONLY. No host links it, and its host name can not exist (`.invalid`).
- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about, and so
  that a second ask with the same key makes no second request.
- An answer of the core that is no answer of the service (`gate.send_failed`: a 4xx whose status and reason the pack is
  not told) stands for "nobody can tell", not for "refused". The service refuses for certain with a 200 that says so.
- A 404 alone proves nothing. The service says `never` when nothing of a name was made and nothing will be: it takes no
  create under that name afterwards.
- A create that leaves under a hold and that the service does not know of is told to no pack: the core waits for the
  proof of the hold's issuer (`wait_for_proof`). So `look_up` must find that proof itself. In the first minute an untold
  create may still be on its way and is `Requested`; after it, the service's own word decides.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- `tests/service/` is the service itself, for the tests of any pack of the tree (`#[path]`): boxes, ends, volumes and
  postings that stand between calls, one fault at a time, and a count of what it took apart from what it was asked.
- The header `Idempotency-Key` is the host's: it writes the act's id there, and a request whose own headers name it does
  not leave. A create says its key as the name of the box, a command as its id, an end in its query.
