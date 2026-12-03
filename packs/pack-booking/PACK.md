# booking

Booking lets someone outside the vault take a host's time on the host's terms.

- The terms are one row, the event type (`booking.event_type`): the hosts, their weekly hours, the lengths offered,
  the step, the buffers, the notice, the booking window, the daily and weekly caps, the routing and the deposit
  terms. `booking.event_type.put` writes it whole.
- A page (`booking.page`) offers event types. `booking.page.publish` answers the page's token ONCE; the row keeps its
  digest. `booking.page.unpublish` takes the page back; published again, the old token stays dead.
- `booking.slots` offers slots: the event type's hours less what `calendar.busy` says is busy at the page's place,
  less live holds and the pack's confirmed bookings, inside the notice and the window, under the caps. A slot is two
  instants; no field of an event is shown.
- `booking.hold` holds one offered slot for one session for `booking.hold.ttl_secs` and answers a hold token once.
  `booking.confirm` turns the hold into an event of `calendar` and answers a cancel token and a move token, derived
  from the hold token: a press again answers the same booking and the same tokens. The caller says the slot on the
  UTC wall too; the event is taken only when `calendar` says its span is the held slot.
- `booking.reschedule` moves the same event to another offered slot (not after its start unless
  `booking.reschedule.after_start` is on); `booking.cancel` cancels it once. An Owner in person needs no token.
- A cancel or a new time said in `calendar` is heard: the booking follows it.
- A deposit: an Owner names the pack that fills the port `booking.payment` (`booking.payment.filler.set`);
  `booking.checkout.open` opens the payment of a held slot; the confirm takes only an authorised deposit; the job
  `booking.deposit.settle` captures, lets go and refunds, each looked up at the far side first; an unconfirmed
  checkout is let go at its lease's end. A visitor's cancel owes what the frozen terms say; a host's cancel owes all.
- Zones: only hosts and visitors in `UTC` are served today; another zone is refused `booking.zone_not_served`.
- Who may press today: a caller who holds the verb's power and is shown the page (an Owner, an admin, an agent's
  Grant). The token is checked and gives no power.
