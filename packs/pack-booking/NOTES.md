# pack-booking: notes of the first build (two runs)

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-booking`, three runs, 4 jobs): `cargo check`
after a one-line edit 0.85 s; the tests 4.63 s (114 tests: 85 in the crate, 29 doors through the base host in one
binary; 0.62 s and 3.27 s an hour earlier at a lower load of the shared machine); 9,042 lines of Rust in the crate
(7,459 under `src/`, of which about 1,370 are the pure modules' own tests; 1,583 under `tests/`). The second run
added 172 lines under `src/` and 207 under `tests/` (net).

Built in the first run: the declaration, the forms, the body (`src/body/`: `mod.rs` the shared parts and the solve,
`terms.rs` the owner's terms, `moves.rs` the moves of a booking, the hearing and the work, `deposit.rs` the deposit),
and the doors. The pure modules were ported before it (`PORTED.md`). Built in the second run: the Owner's return of a
deposit (`booking.deposit.return`, in `deposit.rs`, calling the ported rule `deposit_moves::owner_return`) and the
invitation (`invite.rs`: the job `booking.invite.send`, armed at the confirm, a move and a cancel, calling
`calendar.invite.send`), each with its doors.

## The gate (the brief, section 6), sentence by sentence

| # | State | What is proved, and by which test (`tests/booking/`) |
|---|---|---|
| 1 | PASSED for the zone UTC; NOT PASSED for any other zone (BOOK-N1) | `doors::a_published_page_with_one_event_type_booking_slots_gives_the_same_slots_as_the_oracle_for_the_same_hours_and_busy_spans_and_offers_no_time_at_which_the_host_is_busy`: the door's slots equal the ported solver's, called directly with the same hours and busy spans; the busy hour is offered before the event is put and not after. Another zone: `moves::a_zone_other_than_utc_is_refused_by_its_own_word`. |
| 2 | PASSED in part | `doors::two_visitors_press_one_slot_...`: the first confirm writes the event, the booking's row and the tokens' digests; the second (through a second page: holds are a page's own) is answered `taken` with other slots and writes nothing; the press again answers the first answer and the same links, and writes nothing. NOT PASSED: "in one commit" (the event commits in calendar's own inner act, LADOPT-N5; the claims are stated one tick later by the pack's work, BOOK-N2); "the confirmation" (the record of intake answers is not built). "Exactly one invitation leaves": PASSED as far as a test vault reaches (`invite::a_confirmed_booking_on_a_page_that_names_a_mail_account_asks_one_invitation_to_its_booker_a_press_again_adds_none_a_move_sends_the_next_sequence_and_a_cancel_takes_back_only_what_left`: one invitation row of calendar's, one draft of mail's to the booker alone, a press again and a reopen add none, a move sends the next SEQUENCE, a cancel asks the CANCEL and calendar refuses it `calendar.not_invited` where no invitation left); NOT PASSED: "leaves", counted at a service (CAL4-C-STAND-IN, calendar's: no mail service in a pack's test vault, mail's send ends `gate.not_available_here`), and under calendar's default agreement Setting the invitation is refused `calendar.no_agreement` (`invite::under_calendars_default_agreement_setting_the_invitation_is_refused_and_writes_no_draft`): the page Grant that gives leave to invite the booker is G39. |
| 3 | PASSED in part | `doors::a_press_with_a_forged_token_writes_nothing_and_leaves_a_refusals_receipt_and_a_visitors_read_has_no_field_of_an_event`. NOT PASSED: "a good one leaves a receipt that names the door" (G24: no door for a press that proves a token; a press is a call of a holder of the verb's power). |
| 4 | PASSED against the test filler; NOT PASSED as designed (G58) | (The Owner's return, beside it: `deposits::the_owners_return_owes_the_rest_after_a_late_cancels_part_once_and_lets_a_capture_still_due_go`, each move counted at the far side, an admin refused `grant.missing_power`.) `deposits::a_deposit_through_a_test_filler_of_booking_payment_...`: checkout, authorised, confirm, captured once; the refund's answer is lost while the far side takes it, a close, a reopen and a tick: the look-up finds it, one refund asked once; what went back is not above what came in. Counted at the far side (`teller.ledger`). The amounts stand in the deposit's row as the port's answers proved them, NOT as entries of a line (G58). |
| 5 | PASSED | `deposits::a_checkout_that_is_not_confirmed_is_voided_at_its_leases_end_also_when_the_job_fires_late` (hours late, across a close and a reopen). |
| 6 | PASSED against the test filler, but its echo | `deposits::a_hosts_cancel_heard_from_calendar_and_a_visitors_cancel_in_both_orders_give_one_owed_amount`: the host first (heard: all is owed; the visitor's cancel after it lowers nothing; one refund of all at the far side), and the visitor first (the late part; what is heard after owes nothing more; one refund of the late part). The state alone: `hearing::a_hosts_cancel_heard_from_calendar_and_a_visitors_cancel_in_both_orders_give_one_cancel`. NOT PASSED: "an echo of the owner's own cancel owes nothing" (#10364 is calendar's; no door here makes an echo). The amounts: G58, as in 4. |
| 7 | NOT PASSED: not started | The waitlist (two kinds, three verbs, one job) is not built. |
| 8 | PASSED in part | `readers::a_member_with_no_power_at_the_pages_place_reads_no_hold_token_or_booking_and_the_erase_of_the_event_takes_its_claims_its_booking_row_and_its_tokens`: no power in the place; the powers in another place (the body cuts its own tables to the call's place); the erase with the body switched off, proved by a scan of every stored row for the booker's address and the event's id. The deposit's row: `deposits::the_erase_of_an_event_takes_its_deposits_row_and_the_erase_of_a_page_takes_its_state_its_holds_and_its_checkouts`. NOT PASSED: "the erase is refused with a named Setting while a refund is owed" (BOOK-N4). |
| 9 | PASSED in part | A secret leaving: the pack's rows keep digests only (`doors::two_visitors_...` scans every table for each token; the tokens stand in the Gate's kept answers, see below). NOT PASSED: "a refund holds on the deposit's line before the port call" (G58); "with the page's line empty `booking.constraint.parse` makes no model call" (the verb is not built; MW-1); "a lapsed hold is the only row lost at a hand-over" (G107, no second machine tried). |

The four every pack owes: installed and used with no step by hand (every door); close, reopen and tick
(`moves::after_a_close_a_reopen_and_ticks_the_booking_stands_once_and_a_press_again_answers_the_same`); a second
reader (sentence 8's test); an erase with the body switched off (the same test).

## What the tests found, and what was built for it

- A BODY IS NOT SHOWN THE ROW ITS OWN INNER ACT PUT (BOOK-N2). The confirm cannot state a claim about the event
  `calendar.event.put` just wrote (`memory.source_not_shown`). The booking's facts are stated by the pack's own work
  `booking.facts.state` at the next tick, keyed by the event, carrying no word (the booker is read from the event's
  attendee). They are a machine's claims and land PROPOSED: a reader of believed claims does not count a booking's
  facts until a person accepts them (`readers::the_facts_the_packs_own_work_states_wait_for_approval_...`). The
  pack's own reads use its row `booking.booking`, never the claims.
- A BODY THAT WAITS RE-READS ITS OWN INNER WRITE (BOOK-N3). A confirm that waited on a held `calendar.event.put` ran
  again after the yes, solved again, found the slot busy by the event the put had just written, answered `taken`
  and left the event standing. The writes of calendar's are not waited on: a held write ends the press refused and
  the held write ends with it (`readers::a_confirm_whose_nested_put_is_held_ends_refused_and_leaves_no_event_and_no_booking`).
  So a caller for whom `calendar.event.put` asks cannot press.
- MEMORY REFUSES AN ORIGIN THAT HOLDS THE ROW'S OWN WORDS. The entities' origins are fingerprints of what they are
  and their key; the label is a fixed word.
- THE PACK'S ROW IS A COPY OF THE SLOT. Without the hearing a cancel made in calendar left the hour held for good.
  `booking.heard` reads a heard event again and follows a cancel and a new time.

## Decisions a second reader should weigh

- ONE INVITATION ASKS THREE TIMES under the default policy (reversible work set to never ask): the job's own ask
  (`checkin.class.outbound_send`), then calendar's nested `calendar.invite.send`, then mail's `mail.message.send`.
  The yes to the job does not cover calendar's act (it reaches calendar's own effect, which the job's ask did not
  name). The safe side; nothing is built round it.
- THE INVITATION GOES TO THE EVENT'S ATTENDEE, read from the event through `calendar.read`; no row of the pack keeps
  the booker's address. The request names in `binds` the event, the page (its mail account) and the booking's row.
  The job is armed once by the confirm (a press again is the Gate's kept answer and arms nothing) and again by a
  move (a REQUEST at the next SEQUENCE) and by a cancel (a CANCEL, which calendar sends only to a recipient mail
  says the invitation reached; `calendar.not_invited` ends the job with nothing to take back); calendar's own row
  makes the same invitation again move nothing. A cancel heard from calendar arms nothing (calendar's own).
- A WRITE NAMES AN EFFECT: the invitation's job declares `booking.rows` though its own act writes no row (the core
  refuses a write with none, `pack.write_without_effect`); what leaves is calendar's and mail's declared effects.
- THE OWNER'S RETURN READS THE FAR SIDE: what came in is what the port says NOW (`payment::READ`), never the row
  alone; with no answer the return is refused `booking.payment_unknown` and moves nothing. The pack's amounts of a
  refund are IN ALL (from the first refund on), the old rule's are the rest after the refunds before: the body turns
  one into the other around `owner_return`. While a smaller refund is owed, the rest waits in the row's mark
  `balance_after_refund` until that refund is taken under its own key: nothing in flight is asked again for another
  amount. The return is class `checkin.class.billing`, one-way, in no preset but the Owner's.

- THE SLOT'S WALL TIME COMES FROM THE CALLER. `calendar.event.put` takes a wall time only, and this pack does no
  civil-date arithmetic (zone data and civil time are calendar's until the contract shows them, BOOK-N1).
  `ConfirmAsk` and `MoveAsk` carry the slot on the UTC wall; the pack puts the event, reads it back and takes it
  only when calendar says its span is exactly the slot; else the event is cancelled (a move: put back) and the press
  refused. A caller who says a wrong wall gains nothing he could not do with `calendar.event.put`, whose power he
  must hold. Asked of calendar: a put that takes an instant.
- AN INNER ACT COMMITS BY ITSELF (LADOPT-N5). A confirm whose own batch were refused at the commit after the put
  would leave an event with no booking. The body checks everything it can before the put and takes the event back
  on every refusal it makes itself; a refusal by the vault at the commit is not covered.
- THE TOKENS STAND IN THE GATE'S KEPT ANSWERS. `booking.page.publish`, `booking.hold` and `booking.confirm` answer a
  token, and the Gate keeps a write's answer for a repeat. The alternative (`answer_not_kept`) would answer a press
  again with no links, against sentence 2. No row of the pack keeps a token; the cancel and move tokens are derived
  from the hold token, so nothing is minted twice.
- THE HOLD CHECKS THE OFFER. The old `execute_hold` wrote the hold with no solve. Here a hold of a slot the solver
  does not offer now (the session's own earlier hold apart) is refused `booking.slot_taken`: two sessions on one
  page cannot hold one slot.
- THE CLASSES OF THE DEPOSIT'S JOBS. `booking.deposit.settle` and `booking.checkout.expire` are declared reversible
  work reaching the pack's rows only, so they fire with no ask; the brief names `checkin.class.billing` and the
  guarded effect `booking.payment`. As declared here the money moves in the FILLER's entry (the connector's own
  guarded request); declared as billing, the job would ask at every firing under the default policy. The order's
  owner decides.
- WHO IS A HOST. A cancel or a move with no token is an Owner's in person (a human, an Owner, not reached through
  another pack's body). Every other caller presents the token.
- A MOVE ONTO ITS OWN HOUR. `calendar.busy` cannot leave one event out, so a move to a slot that overlaps the
  booking's own current slot is answered `taken` (the safe side). Asked of calendar: `BusyQuery::except`.
- BUSY IS THE PLACE'S. A host's calendar refs do not narrow `calendar.busy` (no door could attach an account): every
  host is busy whenever any event at the page's place is.
- A PRESS AGAIN AFTER THE SWEEP. The confirmed hold's row is swept at its own end; a press again after it finds no
  hold (`booking.hold_gone`). The old receipt lasted without end.
- THE FILLER DOES NOT CHANGE while a deposit stands open, captured or owed (another pack knows none of the payments).
- An authorisation that lapses at the far side between the confirm and the capture leaves a confirmed booking whose
  deposit reads `voided`: nothing is charged, and nothing tells the host. Not handled.

## Old lines each piece stands for (`B/` = `crates/oneiron/src/booking/` of the old repository)

| New | Lines | Old | Old lines |
|---|---|---|---|
| `lib.rs`, `declaration.rs`, `forms.rs`, `calendar_forms.rs` | 1,143 | `B/mod.rs`, `B/lifecycle/mod.rs`, `oneiron-verb-wire/src/booking/` (4 files), `oneiron-records/src/booking/` (24 files) | 2,791 |
| `body/mod.rs` (the page, the solve, the reads of busy, holds and bookings) | 384 | `B/solver/hold_source.rs`, `B/lifecycle/hold_source.rs`, the read side of `B/solver/oracle.rs`, `B/lifecycle/token.rs`, `B/lifecycle/public_authority.rs` | about 620 |
| `body/terms.rs` | 146 | `B/config.rs` 241 to 762, `B/publication.rs`, `B/publication/mutation.rs` | 1,051 |
| `body/moves.rs` | 553 | `B/lifecycle/transition.rs`, `claim.rs`, `claim/family.rs`, `passport.rs`, `feed_move.rs`, `confirmation_state.rs`, `types.rs` | 2,646 |
| `body/invite.rs` | 48 | the invitation step of `B/lifecycle/transition.rs`; `B/invite_grant/` (6 files, 1,303: DROP, the Gate) | about 120 |
| the Owner's return in `body/deposit.rs` | 43 | `B/lifecycle/owner_card/held_deposit.rs` (the return's moves), `B/lifecycle/deposit.rs` (its rows) | about 400 |
| `body/deposit.rs` (the rest) | 268 | `B/lifecycle/deposit.rs` (the row's moves), `deposit/settle.rs`, `deposit/settle_row.rs`, `deposit/home_fence.rs` | about 1,900 |
| the pure modules (`PORTED.md`) | 3,405 | see `PORTED.md` | about 6,370 |

Not carried on purpose (DROP, the invariant kept): the queue, the lease on the home and the attempts
(`B/lifecycle/door.rs`: the Gate and Run; "a replayed press gets the first answer" is sentence 2's test); the
private receipts and side tables; the hand-over by lists; the private list of due work.

## What stays after an erase, and why

- The erase of an EVENT takes the booking's row, its three token rows, its deposit's row and the pack's claims
  about it (`goes_with`, and a claim's key starts with its subject). Proved by two doors.
- The erase of a PAGE takes its published state, its holds and its checkouts (`erased_with`). Proved by a door.
- What stays: a hold's row and a checkout's row of a booking whose event was erased (ids, digests and moments under
  the page; no word; the sweep deletes the hold at its end); the filler's row (a pack's name); the event type and
  the page themselves (entities of Memory's, erased by hand). The Gate's kept answer of a confirm holds the tokens
  and the booking's id: the scan after the erase found neither the booker's address nor the event's id in any table.
- AN OWED REFUND IS NOT HELD BACK FROM AN ERASE (BOOK-N4): the erase of an event takes its deposit's row while a
  refund is owed; the far side then keeps the money. A fault until the core can hold such an erase back.

## What is NOT done, each with its reason

- A zone other than UTC (BOOK-N1): refused `booking.zone_not_served`. The solver's gap rule stands in the pure
  modules and their tests.
- A press by a visitor through a public door (G24, G36, G39): a press is a call by a holder of the verb's power who
  is shown the page and the event type (an Owner, an admin, an agent's Grant). A caller with the power and no read
  of the place is answered `booking.page_gone`.
- A CANCEL that LEAVES (calendar sends it only to a recipient mail says the invitation reached; no mail service in a
  test vault says so: only the refusal path is proved); a reminder; any other send.
- The deposit as designed: the amounts as entries of a line (G58); the owner's cards of a held deposit;
  `booking.deposit.mark_returned_outside`; `booking.deposit.observed`; the key `booking.deposit.live_money` (the port has no member that tells a test key from a live one); the Setting
  `booking.deposit.rules` (the rule is the frozen terms of the event type); a refund that ends unpaid
  (`deposit_moves::RefundEndedUnpaid`: ported, not called).
- The confirmation record with the intake answers; the cap override of an owner's hold; a constraint in the offer
  (the solver takes one; no verb hands one in); `booking.constraint.parse` and the front (MW-1 for the paid call).
- The abuse rows (the pure rules are ported; no Setting carries the rows, no hook asks): the owner's notice rule
  is not applied (`plan_solve` is handed none).
- The conversion view, the snippet links, the reminders, the personal links, the friend-hangout preset (its row is
  shipped as a declared file, bytes unchanged), the emergency plan, the waitlist, the mail continuation,
  `booking.page.view`, `booking.availability`: not started. Their pure modules are ported and no verb calls them.
- A second machine: nothing was tried on two machines (holds stay on the home machine by the design, G107).
- The key `booking.hold.sweep_every` and `booking.deposit.settle_every` are triggers (a cadence key of the core's),
  not the brief's whole numbers of seconds.

## The names others lean on

- Verbs: `booking.slots`, `booking.hold`, `booking.confirm`, `booking.cancel`, `booking.reschedule`, `booking.read`,
  `booking.event_type.put`, `booking.page.put`, `booking.page.publish`, `booking.page.unpublish`,
  `booking.payment.filler.set`, `booking.checkout.open`, `booking.deposit.return`. Forms: `src/forms.rs`, field by
  field; `PageTerms` gained `invite_from: Option<Id>` (the mail account the invitation leaves from) at its end.
- Kinds: `booking.event_type`, `booking.page` (entities; the document is the terms in JSON); the claims on
  `calendar.event`: `booking.status` (`confirmed`, `cancelled;visitor`, `cancelled;host`), `booking.event_type_ref`
  and `booking.source_page` (an id in 64 hex), `booking.booker` (the address as said); they are stated one tick
  after the confirm and land proposed. `booking.booking` is read through `booking.read`.
- The port `booking.payment`: six operations inside the vault (`open`, `read`, `capture`, `void`, `refund`,
  `find_refunds`), their forms in `src/forms.rs`; one filler for each vault. What a filler must keep: `open` under
  one reference opens nothing twice; `refund` under one refund key refunds nothing twice; every answer names the
  payment's reference and says what the far side holds NOW; `Unknown` when it cannot tell. The test filler
  (`tests/booking/teller.rs`) is shaped on the old payment wire
  (`crates/oneiron-server/src/booking_deposit/stripe.rs`, `stripe/refund.rs`).
- Calendar's names this pack calls, copied in `src/calendar_forms.rs` and compared byte for byte with calendar's
  crate (`tests/booking/real_calendar.rs`, `tests/booking/invite.rs`): `calendar.busy`, `calendar.read`,
  `calendar.event.put`, `calendar.event.cancel`, `calendar.invite.send`; heard: `calendar.event`, `calendar.status`,
  `calendar.wall_time`. The pack's own Grant names the five verbs and the six of mail's that `calendar.invite.send`
  calls inside it (`mail.account.list`, `mail.draft.put`, `mail.draft.put_parts`, `mail.draft.read`,
  `mail.draft.discard`, `mail.message.send`); without them calendar's nested calls are refused
  `grant.missing_power`. `pack-mail` is a dev-dependency for the invitation's doors.
- One outside crate: `serde_json` (the old constraint parser's; the terms' document and the preset row are JSON).
