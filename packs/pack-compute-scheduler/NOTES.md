# pack-compute-scheduler: notes

State: every verb and job has a body. No provider is in this pack; the tests use the stand-in.

Money
- NO BALANCE IN A ROW. A bucket names a line of the core; what is left is worked out from the line and the provider's
  readings each time. `ledger` holds the arithmetic and no row holds its result.
- FOUR PAID VERBS, ONE UNIT EACH. The core compares the unit of a hold with the unit the verb declares, by name, so a
  verb that took its unit from the input could not be declared. Two amounts in two units are never compared, and one
  balance has one unit: credit and cash never stand on one.
- A reading of a balance is one of every account that shares it. It counts for the tranche and the period it was made
  in alone (`opens_at <= through <= as_of <= now`), and one that goes back is not kept.
- WHAT A DRAW COSTS. Beside its hold each draw brings the tail its box may bill while nobody
  looks, and the credit has to last until what the work keeps is gone too. A volume that stands after its box counts at
  the rate of that box. A box or a volume nobody knows has no bound, so nothing new starts beside it.
- WHAT SHUTS A BALANCE until the Owner looked: a charge above its hold, postings that come to no amount, a balance at
  its lower floor, and a word that it may cost money. Postings that cannot be added up settle nothing: the hold stays,
  and the reading they came from stands in `BoxUsageRow.bad_posting`.
- Credit is drawn only where nothing can charge a card: the provider says that no top-up is on and that cash is
  impossible, or, for a balance on the Owner's word, the Owner said both. Silence is no such word.
- Accounts of one `quota_domain` count in one place, whichever balance each draws on.
- An account or a balance that was ended or put in doubt opens again only when the Owner binds the account again.
- THE YES. The row of the Owner's one yes is `compute.cash_yes` and the phase that waits for it is `AwaitYes`. The
  vault's cap on cash (`compute.cash.cap`) counts everything held or charged in the vault in the month, by the calendar
  of UTC; a hold that is open counts in every month until it is closed. The cap of a policy counts what was drawn on it
  since its bucket opened.
- `compute.cash.explain` is made from the offer the attempt holds. It asks the provider again for `still_exact`, which is
  true only where the whole digest is the same, moments included, under the very revisions the offer was made under. A
  provider whose quote carries the moment it was asked at is never exact a moment later: then the yes needs a new ask.

Placing
- One attempt is placed on an account in a pass, since its locks are on what accounts share. One act asks for 32 quotes
  at most. An attempt they run out for midway keeps its turn, and the next pass goes on with the accounts after those
  (`PermitRow.quotes_from`) up to the last one; what is left of that pass is for the attempts behind it.
- TURNS. Those that wait are looked at by turn (`PermitRow.quote_pass`), and within one turn by class, age and key. When a
  pass hits the 32 quotes and leaves a waiting attempt that could ask nobody, each attempt that finished quoting in that
  pass and still waits goes to a turn after every other. So what was starved runs first in the next pass, also before a
  higher class. A pass that leaves nobody unquoted changes no turn and writes nothing for it. An attempt that was kept
  from every account before a quote (by a lock, a rule, a cooldown) had no turn, and keeps its place.
- An offer that waits for the Owner's yes never changes its turn: the yes names the version of its row, and a write would
  void it. So such an attempt asks at its place only within the first half of the quotes, and after that behind the
  attempts that have no offer, with what those leave.
- SILENCE IS NO REFUSAL. That the Gate knows no money of a chosen attempt may mean that its issuer is reserving it. The
  attempt is chosen for again only after `NoRoom`, or once the hold was given back. Until the issuer does one of the
  two it stays `Issuing`, also past the end of its offer, and the pass says `compute.in_doubt`.
- A denial of a balance rests every account that draws on it.
- Everything a start depends on is asked again when it starts: the switch, the rule, the deadline, the workload.
- AN OWNED MACHINE. A call of another pack runs at the place of the act, and the loop is at none of the orders' places.
  So an order that an owned machine may take (`body::home_gpu::may_run_at_home`: an open host, the Owner's own code, no
  image, no volume, no bound on its start) is attended to by `compute.order.home` at its own place, every 15 s while it
  waits. That firing ranks the machines beside everything rented. The loop leaves such an order to it, and brings the
  firing back when the attempt was not written for ten minutes.
- The choice of a machine and its route are one write. The order is placed by the NEXT firing, under a key made from the
  attempt and its round, on that machine alone and with no line to rent from. The attempt goes elsewhere only when the
  order reads as over with no placement and no run in it, or when it was refused before it was ever placed. "No such
  order" of one that was placed is a doubt, and frees nothing. An order that was placed and never told a run counts as used:
  the attempt is finished, and the order says how.
- A machine that did not take the work is left alone by that attempt for five minutes.
- WHOSE CODE. Work is the Owner's own only where the vault's store holds the workload, pinned and not withdrawn, and an
  Owner placed the order in person. The row of a workload does not say who wrote it (COMPUTE-F3).
- A volume is mounted only as it was last listed free, and written by one at a time and only where its provider holds it
  to a size. What a storage domain holds is counted once for all its accounts: peaks, what is under way, and what ended
  since the last listing. The sum stays below the strictest cap among them and below one tebibyte. Where a listing is
  missing nothing grows.

Ending
- `compute.lease.expire` is of the class of deleting items and runs with nobody there to ask: it passes only under a
  row of the Owner's for this pack alone on that class. Without that row it is held, and the box costs until its end.
- Every lease ends when it was not used for the policy's idle time; a command counts as a use until it is told as over,
  or may run no longer. One that is called done has a minute in which that can be taken back.
- While `compute.enabled` is off the loops rest and the guards of what stands still run.
- The rows of creates are kept for good: they are what was paid.
- A scratch volume is deleted in two steps. It is first written as `Deleting`, over the row that showed it free, which a
  mount writes as well; then it is looked at again, and its delete names that row's version (`Down.disposal_rev`).
- A create keeps the workspace, project and binding it was made under, and is looked up and ended there, whatever the
  account is bound to by then.
- No provider's form says what a volume costs (COMPUTE-F4): the rate of the box that made it
  stands for it. That is an estimate from above, and no proof.

Reading
- An Owner reads the balances and leases in reach of the place, and what stands at each provider in the whole vault.
  Everybody else reads their own leases and the buckets a rule of theirs names, with reasons and no figure. An account's
  volumes have no holder, so only an Owner reads them.

For the host that holds the money
- THE HOLD. Its restrictions are the rows in `PermitRow.approved` at their versions: all of them, no other. It stands
  under the Grant the paid act is made by. The paid act compares both, with the line, its generation, the unit, the
  amount, the payer, the provider and the account (`ledger::account_name`), and refuses whatever differs.
- It settles from `BoxUsageRow.invoice` once `last` is set, with `invoice.evidence`: that is made for the one create, so
  two creates of one reading close on two proofs. `invoice.source` is the reading or answer it was taken from.
- Of a create that never left `BoxUsageRow.no_send` is the proof: `End::NotSent`. Where the Gate saw it accepted and the
  provider then refused it, `End::Invoiced { amount: 0 }`.
- An attempt that was taken back while it was `Issuing` keeps its effect and its domains until the Gate says that nothing
  is held for it. Permits that are `Cancelled` with domains in them are where an issuer finds what it has to give back.
- `Closed::Disputed` is a charge above its hold. The attempt is over and its balance stays shut; the amount is for the
  issuer to reconcile as an excess. Where `bad_posting` stands there is no amount, and nothing is settled.
- `RentCashArgs.yes_rev` is the revision of `forms::stored::cash_yes(key, round)`.
- `CashRequest.auth_rev` names a row of another pack, and only the host sees whether an Owner is a person and whether the
  ask was answered once: it checks the three before it holds anything.

Other packs
- The order is `gpu`'s on an owned machine. This pack asks that pack's own verbs (`crate::gpu`) and fills none of its
  ports. The Grant for them is asked at the install.
- `compute.rent.warm_claim` and `.snapshot` are offered and no pack in the tree fills them yet.
- The words of a blocked candidate that are a provider's own stand in that provider's pack.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test, see it red, undo the break, see it green. Each break below was made on 2027-01-03 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: Nothing is paid in cash above what the Owner's caps leave, also with his yes in hand. Guard: `tests/compute/main.rs::cash::a_payment_that_is_not_exactly_the_yes_is_none`. Break: in `src/body/cash.rs`, `cash_fits`, `at_most(words::CAP_REACHED, offer.maximum, left)` becomes `at_most(words::CAP_REACHED, 0, left)`.
- **cash leaves**: Nothing is paid in cash while the Owner's switch for cash is off, also with his yes in hand. Guard: `tests/compute/main.rs::cash::a_payment_that_is_not_exactly_the_yes_is_none`. Break: in `src/body/offers.rs`, `before_the_quote`, `if !settings.cash_enabled() {` becomes `if false && !settings.cash_enabled() {`.
