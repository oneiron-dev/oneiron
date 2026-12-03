# booking

Booking lets someone outside the vault take a host's time on the host's terms.

- The terms are one row, the event type (`booking.event_type`): the hosts, their weekly hours, the lengths offered,
  the step, the buffers, the notice, the booking window, the daily and weekly caps, the routing and the deposit
  terms. `booking.event_type.put` writes it whole.
- A page (`booking.page`) offers event types. `booking.page.publish` answers the page's token ONCE; the row keeps its
  digest. `booking.page.unpublish` takes the page back; published again, the old token stays dead. A page is served
  as it was PUBLISHED: after an edit of the page or of an event type it offers, it opens nothing until it is
  published again (a new token).
- `booking.slots` offers slots: the event type's hours less what `calendar.busy` says is busy at the page's place,
  less live holds and the pack's confirmed bookings, inside the notice and the window, under the caps. A slot is two
  instants; no field of an event is shown.
- `booking.hold` holds one offered slot for one session for `booking.hold.ttl_secs` and answers a hold token once.
  `booking.confirm` turns the hold into an event of `calendar` and answers a cancel token and a move token, derived
  from the hold token: a press again answers the same booking, the revision the confirm recorded and the same
  tokens. The caller says the slot on the UTC wall too; a wall time that is not the slot is refused before anything
  is written. No row keeps a token, and the answers that carry one are kept nowhere.
- `booking.reschedule` moves the same event to another offered slot (not after its start unless
  `booking.reschedule.after_start` is on); `booking.cancel` cancels it once. An Owner in person needs no token.
- A cancel or a new time said in `calendar` is heard: the booking follows it.
- THE INVITATION IS CLOSED UNTIL MAIL'S DRAFT SOURCES ITS RECIPIENTS. A page may name a mail account and the name is
  kept; no invitation is drafted, armed or sent (the word of the close: `booking.invitation_not_offered`). What the
  next point tells is the code kept for the run that opens it. `booking.read` answers no address of the booker.
- The invitation: where the page names a mail account, a confirm pins the booker's address and that account on the
  booking's row and arms one invitation (a job that asks, an outbound send, through `calendar.invite.send`). A move
  and a cancel, also when heard from `calendar`, send the next one. It goes to the pinned booker alone, from the
  pinned account, whatever the event's attendees and the page say later.
- THE MONEY PATH IS CLOSED UNTIL G58. An event type that asks a deposit is not offered: a page that offers one is
  refused at its put and at its publish with `booking.deposit_not_offered`, and `booking.checkout.open`,
  `booking.deposit.return` and `booking.payment.filler.set` answer the same word. No operation of the port
  `booking.payment` is called. Do not offer a paid event type; tell the person that deposits are not available yet.
- Zones: only hosts and visitors in `UTC` are served today; another zone is refused `booking.zone_not_served`.
- Who may press today: a caller who holds the verb's power and is shown the page (an Owner, an admin, an agent's
  Grant). The token is checked and gives no power.
