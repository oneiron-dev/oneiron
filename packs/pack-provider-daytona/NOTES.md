# pack-provider-daytona: notes

State: every entry is built; `exec` and `exec_read` refuse, and every offer says so (`caps.exec: false`).

- No row of a box is kept here. A request that left has a row, so that the word on it finds what it was about, and so
  that a second ask with the same key makes no second request. The row keeps the sandbox's id once it is known: the
  meter names a box by its id alone, and after the delete nothing else says whose it was. A box whose create nobody
  confirmed, and that ended by itself, is metered with an empty lease tag.
- The reads and the deletes of an account leave under a login that is not marked as paid: a paid one refuses every
  request that no hold stands for, and a box that cannot be deleted costs.
- A failed create is told without its status (RP-1). So the limits are read just before it, and a 403, a 409 and a lost
  connection alike stand for "nobody can tell". `look_up` finds the box by its label; when a whole listing does not
  show one that nobody confirmed, it may have come and gone, and the hold waits for the Owner.
- The meter trails by an hour and certifies nothing, so `through` stays at the start of the period. A charge is called
  settled when its box is gone from a whole listing and its last end is an hour old.
- Daytona shows no balance and no card: `cash` and `auto_top_up` are `Unknown`, and the Owner's word on the account
  decides. Floors of 30 dollars (nothing new) and 15 (end all) are a proposal (`guard.rs`).
- A listing of exactly 200 boxes is not whole: no cursor is known.
- The tariff is a constant with its date in `price.rs`; another price is another version of the pack.

Read in Daytona's documentation on 2 Jan 2027, and not proved by a recorded answer:

- `autoStopInterval` and `autoDeleteInterval` are minutes; 0 switches the stop off, 0 deletes at the stop, and a
  negative number switches the delete off. So 15 and 0 are the only values sent.
- `GET /api/sandbox/{id or name}` takes the name too, and the create takes `networkBlockAll`.
- The create also takes `ttlMinutes`, an end by the clock whatever the box does. It would be a hard end, which the
  design does not count on. It is not sent: whether the plain HTTP create takes it has to be tried first.
- VERIFY-B-2 stays open: the calls that run a command in a session are being replaced by others, and no recorded answer
  shows how either reads. The four paths stand in the table of requests and none is sent.
- Whether a create may name a `snapshot` and a size together has to be tried; an offer with no image names none.
