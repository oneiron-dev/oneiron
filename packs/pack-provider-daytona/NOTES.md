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
  settled only when its box is gone from a whole listing and Daytona's own row says `final: true`. No answer we know of
  says so today: until one does, a hold waits for the Owner or for an invoice, and no time that passes lets it go.
- A box stands until it is proved gone, so the maximum holds 24 hours of its disk after the last stop
  (`guard::DELETED_WITHIN_MS`), and the offer says so in `termination.delete_after_stop_ms`. The stop itself is not
  moved: `ends_at` is what the scheduler arms its end by. Whoever asks how long the money must last adds the two. The
  24 hours are a bound we hold money for, not a promise of Daytona's: a box of ours that stands longer puts
  `compute.uncovered_cost` on the meter's page.
- `up` makes the offer again from the workload at the offer's own moment and takes nothing that differs from it, and
  none whose last moment is less than a minute away. Daytona takes no last moment with a create, so a frame that the
  core sends later than that is not stopped (CORE-CHANGE-REQUESTS.md); a box made after the offer's last moment is not
  handed out.
- An account is let go only when every create of it is known to have made nothing or its box is proved gone. One create
  that nobody can confirm keeps the account for good. Another key of the same organization can be bound over it.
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

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test, see it red, undo the break, see it green. Each break below was made once on 2027-01-03 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A box is made only with this pack's idle stop and the delete bound that was priced. Guard: `tests::a_box_is_made_only_with_an_idle_stop_and_a_delete_at_its_stop`. Break: in `src/guard.rs`, `stop_minutes`, `*idle_stop_ms >= IDLE_STOP_MS && idle_stop_ms.is_multiple_of(MINUTE_MS)` becomes `true`.
- **cash leaves**: A create leaves only for the very offer this pack makes for the workload, at its price. Guard: `tests/gate/main.rs::boxes::an_offer_that_is_not_exactly_this_packs_own_makes_nothing`. Break: in `src/body/up.rs`, `checked`, `!held || asked.quoted_at > now || ours.as_ref() != Ok(&asked)` becomes `!held || asked.quoted_at > now`.
- **read/write beyond grant**: The entries of the port, the reads too, answer the scheduler's pack alone. Guard: `tests/gate/main.rs::organizations::another_pack_another_account_and_another_enrolment_are_refused`. Break: in `src/guard.rs`, `from_the_scheduler`, `core.calling_pack() == Some(PACK_COMPUTE)` becomes `true`.
- **sole-copy data lost**: An end leaves only for a box held under this vault's own tag and its own incarnation. Guard: `tests/gate/main.rs::boxes::an_end_is_no_proof_that_the_box_is_gone`. Break: in `src/body/down.rs`, `down`, `ask.resource.owner_tag != bound.tag || ask.resource.incarnation != ask.resource.id` becomes `false`.
