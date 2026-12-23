# pack-booking: notes (the first build in two runs, three mend runs, then a run after the landing)

THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS (the need MAIL-RECIPIENT-SOURCE; the word of the
close: `booking.invitation_not_offered`). The invitation hands the booker's address to mail's draft, and mail's
draft takes no source for a recipient, so an erase of the event leaves the address in the draft. Until mail's names
allow a sourced recipient: the confirm, the move, the cancel and the hearing arm no send; the job
`booking.invite.send` finds nothing and calls nothing; no draft is made and `calendar.invite.send` is never called
(`invite::while_the_invitation_is_closed_...` counts it: none). A page that names a mail account
(`PageTerms::invite_from`) is REFUSED at its put and at its publish with `booking.invitation_not_offered`, before
anything is written, as a paid event type is: the host is told that no invitation goes, and the name is not kept
(`invite::while_the_invitation_is_closed_a_page_that_names_a_mail_account_is_refused_at_its_put_...`; measured
before the third mend: the put was accepted). The publish's check covers a page an earlier version kept with a
name; no door of this version can write one, so the publish's refusal has no door of its own. While closed the
Grant asks none of the invitation's powers (the pack's job `booking.invite.send`, `calendar.invite.send`, mail's six
verbs), the job and its verb are not declared, and no verb declares `booking.invitation_armed` or
`booking.sent_outside` (`src/tests.rs`, `while_the_invitation_is_closed_the_grant_asks_none_of_its_powers_...`;
red before the mend). The invitation's code (`body/invite.rs`, the arming lines in `body/moves.rs`, the declaration's
lines under `if INVITATION_OPEN`) stays in the tree behind `INVITATION_OPEN`, unreached. Every sentence below that
tells of an invitation sent tells of that kept code: its invitation part is NOT PASSED with MAIL-RECIPIENT-SOURCE.
WHOSE NEED MAIL-RECIPIENT-SOURCE IS: mail's AND the core's. The booker's address reaches `calendar.invite.send` only
in the frame, as the core's `Recipient` (core-pack-api, `body.rs`: a role and an address, no source); calendar's
`InviteArgs` carries no recipient. So mail's `DraftArgs` taking a source for each recipient (mail's names) is not
enough alone: calendar cannot hand a source on that it is never given. The core's `Recipient` must carry the row the
address was read from (filed as RECIPIENT-SOURCE in `CORE-CHANGE-REQUESTS.md`), or calendar must take the caller's
`binds` as the sources of its recipients (calendar's choice, in its names). The pack names the booking's row in
`binds` already (`body/invite.rs`). `booking.read` answers `BookingShown` (the first
ten fields of the row's form: ids, states and moments): never the booker's address, never the pinned account; the
address stands on the booking's own row alone, which goes with the event's erase. A move puts the event at the
instants it checked (a UTC instant, in no zone), whatever time kind the host gave the event in calendar since
(`moves::a_booking_whose_event_the_host_edited_into_a_wall_time_in_a_zone_...`).
A booked event the host made a SERIES in calendar (a rule on it) is not moved by a press: `booking.not_movable`,
nothing written (`moves::a_booked_event_the_host_made_a_series_in_calendar_...`; measured before the mend: the move
went through and the series stood on another booking's hour the next day). The host moves his series in calendar.
Nor is it CANCELLED by a press, the visitor's token or the host's: `calendar.event.cancel` ends the whole event,
rule and all, and calendar's names offer no cancel of one occurrence, so `booking.cancel` answers
`booking.not_movable` and writes nothing (`moves::a_booked_event_the_host_made_a_series_in_calendar_is_not_cancelled_...`;
measured before the third mend: the visitor's press answered `booking.cancelled` and ended every later occurrence
of the host's series). The host cancels his series in calendar.

THE MONEY PATH IS CLOSED UNTIL G58. A paid event type (one whose terms ask a deposit) is refused with
`booking.deposit_not_offered` at the page's put and at its publish, and wherever a press would reach one;
`booking.checkout.open`, `booking.deposit.return` and `booking.payment.filler.set` answer the same word; the jobs
`booking.deposit.settle` and `booking.checkout.expire` find nothing. NO operation of the port `booking.payment` is
called (`body/mod.rs`, `MONEY_PATH_OPEN`). The deposit's code (`body/deposit.rs`, `deposit_moves.rs`,
`deposit_terms.rs`, the deposit's branches of the confirm, the move, the cancel and the hearing) STAYS IN THE TREE,
UNREACHED, for the run that opens the path once money that comes in is the core's to account for. SENTENCES 4, 5 AND
6'S AMOUNTS, AND 9'S REFUND HOLD: NOT PASSED with G58 (CLOSED).

The three numbers (on the builders' machine, `tools/crate_seconds.sh pack-booking`, 4 jobs): `cargo check`
after a one-line edit 1.29 s; the tests 8.05 s, build and run (118 tests: 87 in the crate, 31 doors through the base
host in one binary, which runs in 4 to 19 s as the shared machine's load goes); 9,225 lines of Rust in the crate
(7,697 under `src/`, of which about 1,430 are the pure modules' own tests; 1,528 under `tests/`). The mend run
changed 415 lines in and 177 out under `src/` (net 238: about 180 of code, about 55 of unit tests) and 361 in and
416 out under `tests/` (net 55 fewer: the doors of the deposit left with the close of the money path).
After the second mend run (the move's two rules, the close of the invitation, the answer of `booking.read`): 119
tests (87 in the crate, 32 doors, which ran in 2.6 s); 9,307 lines of Rust (7,764 under `src/`, 1,543 under
`tests/`); the run changed 87 lines in and 21 out of code under `src/` (about half of the 87 are notes in the
code), 6 in and 5 out of the unit tests, 140 in and 125 out under `tests/` (the three doors of the invitation left
with its close; four doors came). `cargo check` after the run's edits: 4.0 s, measured once by hand, not by
`tools/crate_seconds.sh`.
After the third mend run (the cancel of a series refused, a page naming a mail account refused at its put and its
publish, the Grant and the declaration without the invitation's powers and effects, the need of a sourced
recipient said): 120 tests (87 in the crate, 33 doors); 9,374 lines of Rust (7,793 under `src/`, 1,581 under
`tests/`); the run changed 62 lines in and 40 out under `src/` (about half of them notes in the code; 14 in and 13
out of the unit test) and 44 in and 6 out under `tests/`. `tools/crate_seconds.sh pack-booking` on the builders'
machine: `cargo check` after a one-line edit 0.86 s, the tests 5.31 s.

Built in the first run: the declaration, the forms, the body (`src/body/`: `mod.rs` the shared parts and the solve,
`terms.rs` the owner's terms, `moves.rs` the moves of a booking, the hearing and the work, `deposit.rs` the deposit),
and the doors. The pure modules were ported before it (`PORTED.md`). Built in the second run: the Owner's return of a
deposit and the invitation (`invite.rs`). The mend run (after a second reader's 50 lines): the close of the money
path; the invitation bound to the booking's own row; the published cards pinned to versions; the wall check before
any write; the recorded first answer of a press again; the stored host binding on a move; answers with a bearer link
kept nowhere; and the doors that proved less than their names, renamed or made to prove it.

## The gate (the brief, section 6), sentence by sentence

| # | State | What is proved, and by which test (`tests/booking/`) |
|---|---|---|
| 1 | PASSED IN PART | `doors::a_published_page_with_one_event_type_booking_slots_gives_the_slots_computed_by_hand_for_fixed_hours_and_busy_spans_and_offers_no_time_at_which_the_host_is_busy`: the door's slots equal slots computed BY HAND (one host, 09:00 to 17:00 UTC on the hour; nothing busy; one busy hour; a busy span that cuts into two hours). NOT PASSED: "the same slots as today's oracle" over routing and a zone other than UTC (BOOK-N1: no civil time in the contract; another zone is refused, `moves::a_zone_other_than_utc_is_refused_by_its_own_word`), and each host's OWN busy union (see NOT done: a host's calendar refs do not narrow `calendar.busy`). |
| 2 | PASSED IN PART; its clause "exactly one invitation leaves" NOT PASSED with MAIL-RECIPIENT-SOURCE (THE INVITATION IS CLOSED; the close: `invite::while_the_invitation_is_closed_...`) | `doors::two_presses_of_one_slot_by_a_holder_of_the_power_through_two_pages_...`: the first confirm writes the event, the booking's row and the tokens' digests; the second press (through a second page: holds are a page's own) is answered `taken` with other slots and writes nothing; a press again (a NEW call that re-presents the hold token) is answered the recorded answer and the same links and writes nothing; no row of any table keeps a link. The recorded answer outlives a move and the sweep of the hold: `moves::a_press_again_is_answered_the_revision_the_confirm_recorded_after_a_move_after_the_sessions_next_hold_replaced_its_hold_and_after_the_sweep`. NOT PASSED: "two VISITORS" admitted by the page's token (G24); a repeat of the SAME call id (the answers that carry a link are kept nowhere, so the Gate answers such a repeat an empty output, and a press again by a new call is answered from the rows: `doors::a_repeat_of_one_call_id_of_a_confirm_is_answered_an_empty_output_and_writes_nothing_and_a_press_again_by_a_new_call_gets_the_recorded_answer`); "in one commit" (LADOPT-N5: the event commits in calendar's own inner act; the claims are now stated in the confirm's own commit, written from the event its put wrote: `readers::the_confirm_states_the_bookings_facts_in_its_own_act_and_an_owners_press_lands_them_believed_at_once`); "the confirmation" (the record of intake answers is not built: the page keeps no intake questions yet). A press of a caller for whom `calendar.event.put` asks WAITS on the held put and, after the Owner's yes, books once on the event the put wrote; a no leaves no event and no booking: `readers::a_confirm_by_a_caller_for_whom_calendars_put_asks_waits_on_it_and_after_the_yes_books_once_on_its_event_and_after_a_no_leaves_none`. "Exactly one invitation leaves": PASSED as far as a test vault reaches (`invite::a_confirmed_booking_on_a_page_that_names_a_mail_account_asks_one_invitation_and_calendar_drafts_one_mail_to_its_booker_a_press_again_adds_none_a_move_drafts_the_next_sequence_and_a_cancel_is_refused_where_no_invitation_left`, and `invite::a_move_and_a_cancel_heard_from_calendar_each_reach_the_invitation_which_goes_to_the_pinned_booker_alone_from_the_pinned_account_although_an_attendee_was_added_and_the_page_edited_and_then_erased_since`); NOT PASSED: "leaves", COUNTED AT A MAIL SERVICE (the doors count calendar's row of the invitation and mail's draft; a stand-in of the mail service on loopback is not set up in this pack's doors yet), and under calendar's default agreement Setting the invitation is refused `calendar.no_agreement` (`invite::under_calendars_default_agreement_setting_the_invitation_is_refused_and_writes_no_draft`): the page Grant that gives leave to invite the booker is G39. |
| 3 | PASSED IN PART | `doors::a_press_by_a_holder_of_the_power_with_a_forged_page_token_writes_nothing_and_leaves_a_refusals_receipt_and_a_read_of_slots_has_no_field_of_an_event`. NOT PASSED: the same at a VISITOR's door, and "a good one leaves a receipt that names the door" (G24, G36: no door admits a press that proves a token; a press is a call of a holder of the verb's power). |
| 4 | NOT PASSED with G58 (CLOSED) | THE MONEY PATH IS CLOSED. The close itself: `deposits::a_page_that_offers_a_paid_event_type_is_refused_at_its_put_and_at_its_publish_with_deposit_not_offered_a_type_that_turns_paid_after_the_publish_is_not_offered_and_the_payment_filler_is_never_called`. |
| 5 | NOT PASSED with G58 (CLOSED) | The close: `deposits::the_checkout_the_owners_return_and_the_naming_of_a_filler_answer_deposit_not_offered_the_deposits_settle_job_fires_and_writes_nothing_and_the_payment_filler_is_never_called`. |
| 6 | The state: PASSED. The amounts: NOT PASSED with G58 (CLOSED) | `hearing::a_hosts_cancel_heard_from_calendar_and_a_visitors_cancel_in_both_orders_give_one_cancel`: the host's cancel said in calendar and heard, then the visitor's; and the visitor's first, then the host's own cancel said in calendar and heard: one cancel each way, nothing written by the second. A booked event the host made a series is cancelled by no press (`moves::a_booked_event_the_host_made_a_series_in_calendar_is_not_cancelled_by_a_press_and_nothing_is_written`). NOT PASSED: "one owed amount", and "an echo of the owner's own cancel owes nothing" (#10364: the echo is an import of calendar's from a far calendar; no door here makes one). |
| 7 | NOT PASSED: not built | The waitlist (two kinds, three verbs, one job; the reading's line 24). It needs G24 and G39 for the claim link. |
| 8 | PASSED IN PART | `readers::a_member_with_no_power_at_the_pages_place_reads_no_hold_token_or_booking_and_the_erase_of_the_event_takes_its_claims_its_booking_row_with_the_pinned_recipient_and_its_tokens`: no power in the place; the powers in another place; the erase with the body switched off, proved by a scan of every stored row for the booker's address (the booking's row now holds it: it goes with the event) and the event's id. NOT PASSED: the deposit's row and "the erase is refused with a named Setting while a refund is owed" (G58, CLOSED; then BOOK-N4); "in the erase's commit" is the core's erase. |
| 9 | PASSED IN PART | A secret leaving: no row of ANY table keeps a link (the door of sentence 2 scans every table for the page's, the holds', the cancel and the move token, the Gate's tables included: `answer_not_kept` on publish, hold and confirm). NOT PASSED: "a refund holds on the deposit's line before the port call" (G58, CLOSED); "no payment key" (no payment is made: CLOSED); "with the page's line empty `booking.constraint.parse` makes no model call" (the verb is not built; G153, MW-1); "a lapsed hold is the only row lost at a hand-over" (G107, no second machine tried). |

The four every pack owes: installed and used with no step by hand (every door); close, reopen and tick
(`moves::after_a_close_a_reopen_and_ticks_the_booking_stands_once_and_a_press_again_answers_the_same`); a second
reader (sentence 8's test); an erase with the body switched off (the same test).

## What the tests found, and what was built for it

- THE CONFIRM STATES THE BOOKING'S FACTS IN ITS OWN ACT (BOOK-N2, answered by the core: an act is shown the row
  its own inner act just put). The four facts (the event type, the page, the status, the booker the booking's row
  pins) are claims about the event `calendar.event.put` just wrote, written from that event (they go with its
  erase), stated by the caller's hand in the confirm's own commit. A press of the Owner's lands them approved: a
  reader of believed claims counts them at once, with no tick between
  (`readers::the_confirm_states_the_bookings_facts_in_its_own_act_and_an_owners_press_lands_them_believed_at_once`;
  run red before: they were the pack's own work's claims, PROPOSED, one tick later). The work `booking.facts.state`
  is removed: nothing else enqueued it. The pack's own reads use its row `booking.booking`, never the claims.
- A CONFIRM WAITS ON ITS HELD PUT (BOOK-N3, answered by `CoreCalls::inner_outcome`). The core finds an inner act
  by its place among the act's calls, so the resumed confirm asks what became of its put AFTER the same solve's
  calls and BEFORE it judges that solve (which now finds the slot busy by its own event). Handed the put that ran,
  it books on the event that put wrote, asks the solver only which hosts the slot binds (the busy time of its own
  event set apart: `SolveAsk::own_event`) and never puts again; a lapsed hold is judged at the press, not after the
  yes. A no to the put leaves no event and no booking
  (`readers::a_confirm_by_a_caller_for_whom_calendars_put_asks_waits_on_it_and_after_the_yes_books_once_on_its_event_and_after_a_no_leaves_none`;
  run red before: the press ended refused `booking.calendar_no_answer`). The move and the cancel ask the same at
  their write's place (after the same reads); their write's answer, made from the event's row, is handed as done
  and not at hand, so the move reads the event's revision again and the cancel takes the one it read
  (`readers::a_move_by_a_caller_for_whom_calendars_put_asks_waits_on_it_and_after_the_yes_moves_the_same_event_once`,
  `readers::a_cancel_by_a_caller_for_whom_calendars_cancel_asks_waits_on_it_and_after_the_yes_cancels_once_as_the_visitors`;
  both run red before: `booking.calendar_no_answer`). A confirm's put of a new event is handed its answer; were it
  held back, the confirm would end refused (it cannot name the event otherwise).
- A RESUMED ACT IS NOT REFUSED AFTER ITS WRITE RAN, where the pack can see to it (the second reading of the held
  path, its lines A and B). The move judges "the booking has started" ONCE, at the press, before any put, and not
  again at the yes's moment; its put names the booking's row and its event type's, so a change of the rows its host
  checks read drops the put at the yes
  (`readers::a_move_pressed_before_the_start_and_said_yes_to_after_the_start_stands_and_the_booking_and_its_event_agree`;
  run red before: `booking.not_movable`, the event at the new hour, the booking at the old). The confirm's put names
  the page's entity and state rows: a page unpublished, re-tokened or edited while the Owner decides drops the put,
  and no event is written, however often the Owner says yes
  (`readers::a_held_confirm_whose_page_is_unpublished_while_the_owner_decides_leaves_no_event_without_a_booking`;
  run red before: one event, no booking). The resumed confirm's solve sets every session's hold aside (its put took
  the slot), so a hold another visitor took after this confirm's 300 s hold lapsed while the Owner decided does not
  refuse it (`readers::a_held_confirm_said_yes_to_after_its_hold_lapsed_and_another_visitor_held_the_slot_books_once_on_its_one_event`;
  run red before: `booking.slot_taken`, one event, no booking). The cancel's resume refuses nothing after its
  cancel ran: no change there.
  WHICH OF THE TWO the order offered: NEITHER is built. The hold's lease still runs from the press, and the slot is
  not kept from other presses while the ask is open: the Gate applies nothing of a waiting answer (no lease can be
  written by the press that waits), and no body is told that an ask on a row is open (the need BOOK-N6). LEFT until
  BOOK-N6: a second visitor who holds the slot after the lapse, and whose own held confirm the Owner says yes to
  FIRST, books it; the first confirm's resume then finds the slot bound by that booking and is refused
  `booking.slot_taken`, and the event its put wrote stands with no booking: no state of a booking names it yet (NOT
  DONE). Also left, on the closed money path (not touched): a visitor's move sets its refund ceiling at the
  resume's moment.
- MEMORY REFUSES AN ORIGIN THAT HOLDS THE ROW'S OWN WORDS. The entities' origins are fingerprints of what they are
  and their key; the label is a fixed word.
- THE PACK'S ROW IS A COPY OF THE SLOT. Without the hearing a cancel made in calendar left the hour held for good.
  `booking.heard` reads a heard event again and follows a cancel and a new time.

## Decisions a second reader should weigh

- THE POINTS BELOW ON THE INVITATION TELL OF ITS CODE AS KEPT IN THE TREE: UNREACHED WHILE THE INVITATION IS CLOSED.
- ONE INVITATION ASKS THREE TIMES under the default policy (reversible work set to never ask): the job's own ask
  (`checkin.class.outbound_send`), then calendar's nested `calendar.invite.send`, then mail's `mail.message.send`.
  The yes to the job does not cover calendar's act (it reaches calendar's own effect, which the job's ask did not
  name). The safe side; nothing is built round it.
- THE INVITATION IS BOUND TO THE BOOKING. The booker's address and the mail account are PINNED on the booking's row
  at the confirm (`BookingSeen::booker`, `BookingSeen::invite_from`). The job mails that address alone, from that
  account: an attendee added to the event later is mailed nothing, and an edit or an erase of the page neither
  suppresses the CANCEL nor moves the send to another account. The METHOD is decided when the job runs, from the
  event as `calendar.read` says it then: a cancel said in calendar is a CANCEL although the booking's row still says
  confirmed. The request names in `binds` the event and the booking's row (its recipient, its account): one yes
  covers them at the versions the ask froze. The job is armed by the confirm, by a move and by a cancel, and by a
  move and a cancel HEARD from calendar (old `lifecycle/feed_move.rs` 7 to 16); calendar's own row makes the same
  invitation again move nothing. The row goes with the event's erase, and the address with it.
- THE DRAFT'S RECIPIENT HAS NO LINEAGE YET (the reading's line 14). The draft is mail's, written by calendar inside
  `calendar.invite.send`; mail's `DraftArgs` takes no source for its recipients and calendar's `InviteArgs` hands
  none on. What this pack can do is done: the recipient comes from the booking's row and that row is named in
  `binds`. That the erase of the booking takes the recipient out of mail's draft needs a field of mail's and of
  calendar's (`// NAMES[mail]`, `// NAMES[calendar]` in `body/invite.rs`): NOT DONE, written for the order's owner.
- WHAT A PRESS DECLARES. Confirm, move, cancel and the hearing entry declare `booking.invitation_armed` beside
  `booking.rows` (not guarded: the armed job is the send, and it asks at its own firing); the job declares the
  guarded `booking.sent_outside`.
- THE OWNER'S RETURN READS THE FAR SIDE: what came in is what the port says NOW (`payment::READ`), never the row
  alone; with no answer the return is refused `booking.payment_unknown` and moves nothing. The pack's amounts of a
  refund are IN ALL (from the first refund on), the old rule's are the rest after the refunds before: the body turns
  one into the other around `owner_return`. While a smaller refund is owed, the rest waits in the row's mark
  `balance_after_refund` until that refund is taken under its own key: nothing in flight is asked again for another
  amount. The return is class `checkin.class.billing`, one-way, in no preset but the Owner's.

- THE SLOT'S WALL TIME COMES FROM THE CALLER AND IS CHECKED BEFORE ANY WRITE. `calendar.event.put` takes a wall time
  only. `ConfirmAsk` and `MoveAsk` carry the slot on the UTC wall; the pack turns the two wall times into instants
  itself (`civil_time::utc_wall_instant`: the UTC wall needs no zone data) and refuses the press unless they are the
  slot's, BEFORE the put. No event is written and then cancelled, and no move is put back. Every other zone stays
  refused (BOOK-N1). Asked of calendar: a put that takes an instant.
- AN INNER ACT COMMITS BY ITSELF (LADOPT-N5). A confirm whose own batch were refused at the commit after the put
  would leave an event with no booking. The body checks everything it can before the put; a refusal by the vault at
  the commit is not covered.
- NO ROW KEEPS A LINK, THE GATE'S INCLUDED. `booking.page.publish`, `booking.hold` and `booking.confirm` answer a
  bearer link and declare `answer_not_kept`. A press again is answered by the body: the cancel and the move token
  are derived from the hold token the press presents, and the booking and the revision the confirm RECORDED are
  found by the hold token's digest in a row that goes with the event (`TokenRow::first_revision`), also after a
  move raised the event's revision and after the sweep deleted the hold's own row. A repeat of the SAME call id of
  one of the three verbs is answered an EMPTY output by the Gate (its rule for an answer that is not kept): a caller
  who lost the answer of a confirm presses again with a new call and is answered from the rows; a lost answer of a
  hold is a hold taken again (the session's new hold replaces the first); a lost answer of a publish is a publish
  again (a new token). Sentence 2's "a replayed press gets the first answer and the same links" therefore holds for
  a press again, and NOT for a repeat of one call id: the price of keeping no link in any row.
- A HELD PRESS KEEPS ITS TOKENS UNTIL IT IS DECIDED (measured, not a door): while a confirm waits for an ask, the
  Gate's row of the held act holds the caller's frame, the page's and the hold's token in it; once the act ended, no
  table holds them. A frame is the caller's own input and the Gate's to keep; a visitor's door that stamps digests
  is G24.
- THE PUBLISHED CARDS ARE PINNED. A publish records the version of the page's row and of each offered event type's
  row. A press opens the page only while its row stands at that version, and an event type is offered, held and
  confirmed only while its row does: an edit of the page or of an offered type needs a new publish (the guarded
  verb, as the first), and a hold of a type that left the page is not confirmed. A put of a published page takes it
  back in its own commit (the page's state says unpublished, and `PageStored::published` answers false); an edit of
  an offered type is caught by the pin at the next press. THE COST: a publish answers a new
  token, so the link the host gave out dies with every edit. A publish that keeps the link of an unchanged page
  needs an answer form with an optional token: not built.
- A MOVE KEEPS THE HOSTS IT WAS CONFIRMED WITH, ALL OF THEM. The booking's row stores the digests of its hosts; a
  move solves exactly those, with today's hours of each. Once one of them left the event type the move is refused
  `booking.not_movable`. The old code stored the whole binding (hours too); here the hours of a bound host are the
  event type's of today.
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
- UNDO IS SAID ONLY WHERE A VERB UNDOES. `booking.hold`, `booking.event_type.put`, `booking.page.put` and
  `booking.payment.filler.set` say `Unstated` (no verb releases a hold or restores the terms before); a move is
  undone by a move back, a confirm by the cancel, publish and unpublish by each other.
- THE FILLER DOES NOT CHANGE while a deposit stands open, captured or owed (another pack knows none of the payments).
- An authorisation that lapses at the far side between the confirm and the capture leaves a confirmed booking whose
  deposit reads `voided`: nothing is charged, and nothing tells the host. Not handled.

## Old lines each piece stands for (`B/` = `crates/oneiron/src/booking/` of the old repository)

| New | Lines | Old | Old lines |
|---|---|---|---|
| `lib.rs`, `declaration.rs`, `forms.rs`, `calendar_forms.rs` | 1,143 | `B/mod.rs`, `B/lifecycle/mod.rs`, `oneiron-verb-wire/src/booking/` (4 files), `oneiron-records/src/booking/` (24 files) | 2,791 |
| `body/mod.rs` (the page, the solve, the reads of busy, holds and bookings, the close of the money path) | 415 | `B/solver/hold_source.rs`, `B/lifecycle/hold_source.rs`, the read side of `B/solver/oracle.rs`, `B/lifecycle/token.rs`, `B/lifecycle/public_authority.rs` | about 620 |
| `body/terms.rs` | 143 | `B/config.rs` 241 to 762, `B/publication.rs`, `B/publication/mutation.rs` | 1,051 |
| `body/moves.rs` | 619 | `B/lifecycle/transition.rs`, `claim.rs`, `claim/family.rs`, `passport.rs`, `feed_move.rs`, `confirmation_state.rs`, `types.rs` | 2,646 |
| `body/invite.rs` | 61 | the invitation step of `B/lifecycle/transition.rs`, the revised REQUEST of `B/lifecycle/feed_move.rs` 7 to 16; `B/invite_grant/` (6 files, 1,303: DROP, the Gate) | about 130 |
| the Owner's return in `body/deposit.rs` | 43 | `B/lifecycle/owner_card/held_deposit.rs` (the return's moves), `B/lifecycle/deposit.rs` (its rows) | about 400 |
| `body/deposit.rs` (the rest; CLOSED, unreached) | 287 | `B/lifecycle/deposit.rs` (the row's moves), `deposit/settle.rs`, `deposit/settle_row.rs`, `deposit/home_fence.rs` | about 1,900 |
| the pure modules (`PORTED.md`) | 3,405 | see `PORTED.md` | about 6,370 |

Not carried on purpose (DROP, the invariant kept): the queue, the lease on the home and the attempts
(`B/lifecycle/door.rs`: the Gate and Run; "a replayed press gets the first answer" is sentence 2's test); the
private receipts and side tables; the hand-over by lists; the private list of due work.

## What stays after an erase, and why

- The erase of an EVENT takes the booking's row (with the booker's address and the mail account it pins), its three
  token rows and the pack's claims about it (`goes_with`, and a claim's key starts with its subject). Proved by
  `readers::a_member_with_no_power_...`: the address is found in the booking's row before the erase and in NO table
  after it, with the pack's body switched off.
- The erase of a PAGE takes its published state (the token's digest and what the publish pinned) and its holds
  (`erased_with`): `readers::the_erase_of_a_page_takes_its_published_state_and_its_holds_and_its_token_opens_nothing`.
- What stays: a hold's row of a booking whose event was erased (ids, digests and moments under the page; no word;
  the sweep deletes it at its end); the event type and the page themselves (entities of Memory's, erased by hand).
  No answer with a link is kept by the Gate any more.
- WHAT AN ERASE DOES NOT REACH YET (the second reader's line 14; MEASURED in this run by a scan of every table
  after the erase of an event whose invitation was drafted, in a vault with calendar and mail; the experiment is
  not a door of the build, since it pins a fault of two other packs): the booker's address is gone from this
  pack's row and claim, from calendar's attendee claim and from mail's parts, and STILL STANDS IN ONE RECORD OF
  MAIL'S DRAFT, as its recipient. Mail's draft takes no source for its recipients, and `calendar.invite.send` hands
  none on (the calendar part is written from the event and goes with it). This pack names the booking's row in the
  send's `binds`; the lineage needs a field of mail's draft and of calendar's verb (written for the order's owner).
- (CLOSED WITH THE MONEY PATH) An owed refund is not held back from an erase (BOOK-N4): no deposit's row is written
  today, so nothing is owed.

## What is NOT done, each with its reason (the second reader's lines by their numbers)

- THE MONEY PATH (lines 1 to 7, 10, the money of 15, 19, 20, and 23, 34, 42, 43, 44): CLOSED UNTIL G58. None of them is
  mended inside the closed code. For the run that opens it, the reading's lines are the list: bind a payment to its
  exact hold and its frozen terms (1, 44); one checkout and one expiry for each payment (2, 23); a captured checkout
  that expired goes the durable refund way (3); a capture found larger than what is kept owes the difference (4);
  a refund on its way is not a refund taken (5); an erase is held back while money is owed (6, BOOK-N4); the filler
  is proved installed and `booking.deposit.live_money` stands as a risky Setting, off (7, 42); a heard cancel is
  timed by calendar's own `status_said_at`, and a visitor's press after calendar's cancel takes the host's way
  for the money as it now does for the state (10); the money's verbs declare money leaving, a quote and a hold on
  the line (15); intent, effect and outcome are split at the close (19); the return reads the far side first (43);
  a back-off for each payment (34).
- A zone other than UTC (BOOK-N1; line 29): refused `booking.zone_not_served`. The solver's gap rule stands in the
  pure modules and their tests. The reading says the old zone tables could come as an outside crate: not decided
  here.
- A press by a visitor through a public door (G24, G36, G39; lines 17, 18): a press is a call by a holder of the
  verb's power who is shown the page and the event type. The doors say so in their names.
- EACH HOST'S OWN BUSY UNION (line 30): not built. `calendar.busy` is read once for the page's place and given to
  every host, so a host is busy whenever ANY event at the place is (the safe side: no ref ever frees time); a move
  onto a slot that overlaps the booking's own event is answered `taken`, because `calendar.busy` cannot leave one
  event out. It needs two names: what a host's `calendar_refs` are of calendar's (an account's id), and a
  `BusyQuery` that leaves one event out.
- THE BOOKING HOME (line 26): publish, page put, unpublish and confirm are not fenced to one machine, and no word
  `booking.not_the_home` exists. A verb cannot be declared to run on the home machine only: NOT PASSED with BOOK-N5.
- Two machines (line 27): nothing was tried on two machines; the page's state and the holds travel as every row does
  (`KindDecl::stays_on_one_machine` exists and is not used yet; the hand-over of such rows is G107).
- THE WAITLIST (line 24; sentence 7): not built.
- `booking.constraint.parse` and its two-stage front (lines 28, 32): not built; the pure reader is ported, no entry
  calls a model (G153, MW-1).
- The abuse rows (line 35): the pure rules are ported; no Setting carries the rows and no hook asks; the owner's
  notice rule is not applied.
- The conversion view and the reminders (line 36), the personal links' revoke (line 37), the friend-hangout's soft
  confirm (line 38), the emergency plan's pick (line 39): not built. Their pure modules are ported with their tests
  and no verb calls them (line 49: they stay exported for the runs that build their entries; the order's owner may
  rather take them out of the crate until then).
- A MAIL COUNTED AT A SERVICE (line 22): the invitation's doors count calendar's row and mail's draft. The stand-in
  of the mail service is a file of mail's own tests, not a helper another pack's doors can call; with it the REQUEST
  and the CANCEL would be counted where they arrive, and a CANCEL that leaves could be proved.
- The lineage of the draft's recipient (line 14): see "What stays after an erase".
- The confirmation record with the intake answers; the cap override of an owner's hold; a constraint in the offer.
- `booking.page.view`, `booking.availability`, the mail continuation, the snippet links' verb: not started.
- A publish that keeps the link of an unchanged page (see THE PUBLISHED CARDS ARE PINNED).
- The keys `booking.hold.sweep_every` and `booking.deposit.settle_every` are triggers (a cadence key of the core's),
  not the brief's whole numbers of seconds.

## The names others lean on

- Verbs: `booking.slots`, `booking.hold`, `booking.confirm`, `booking.cancel`, `booking.reschedule`, `booking.read`,
  `booking.event_type.put`, `booking.page.put`, `booking.page.publish`, `booking.page.unpublish`; and, CLOSED
  (`booking.deposit_not_offered`): `booking.payment.filler.set`, `booking.checkout.open`, `booking.deposit.return`.
  Forms: `src/forms.rs`, field by field. `BookingSeen` gained at its end `booker: String` and
  `invite_from: Option<Id>` (the invitation's pinned recipient and account). The answers of publish, hold and
  confirm are kept nowhere.
- Kinds: `booking.event_type`, `booking.page` (entities; the document is the terms in JSON); the claims on
  `calendar.event`: `booking.status` (`confirmed`, `cancelled;visitor`, `cancelled;host`), `booking.event_type_ref`
  and `booking.source_page` (an id in 64 hex), `booking.booker` (the address as said); they are stated one tick
  after the confirm and land proposed. `booking.booking` is read through `booking.read`.
- NOT CALLED WHILE THE MONEY PATH IS CLOSED. The port `booking.payment`: six operations inside the vault (`open`, `read`, `capture`, `void`, `refund`,
  `find_refunds`), their forms in `src/forms.rs`; one filler for each vault. What a filler must keep: `open` under
  one reference opens nothing twice; `refund` under one refund key refunds nothing twice; every answer names the
  payment's reference and says what the far side holds NOW; `Unknown` when it cannot tell. The test filler
  (`tests/booking/teller.rs`) is shaped on the old payment wire
  (`crates/oneiron-server/src/booking_deposit/stripe.rs`, `stripe/refund.rs`).
- Calendar's names this pack calls (`tests/booking/real_calendar.rs`, `tests/booking/invite.rs`), their forms the types
  of `forms-calendar`, the crate calendar publishes them in: `calendar.busy`, `calendar.read`,
  `calendar.event.put`, `calendar.event.cancel`, `calendar.invite.send`; heard: `calendar.event`, `calendar.status`,
  `calendar.wall_time`. The pack's own Grant names the five verbs and the six of mail's that `calendar.invite.send`
  calls inside it (`mail.account.list`, `mail.draft.put`, `mail.draft.put_parts`, `mail.draft.read`,
  `mail.draft.discard`, `mail.message.send`); without them calendar's nested calls are refused
  `grant.missing_power`. `pack-mail` is a dev-dependency for the invitation's doors.
- One outside crate: `serde_json` (the old constraint parser's; the terms' document and the preset row are JSON).

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A press on a booking page must prove the published page token. Guard: `tests/booking/main.rs::doors::a_press_with_a_forged_page_token_writes_nothing`. Break: in `src/body/mod.rs`, `open_page`, `|| state.token_digest != Some(token_digest(token))` becomes `|| false && state.token_digest != Some(token_digest(token))`.
- **read/write beyond grant**: only the booking's own cancel or move token opens that press; another token opens nothing. Guard: `tests/owner_key_booking.rs::owner_key_booking`. Break: in `src/body/moves.rs`, `booking_for`, `if kept.digest != token_digest(token) {` becomes `if false && kept.digest != token_digest(token) {`.
