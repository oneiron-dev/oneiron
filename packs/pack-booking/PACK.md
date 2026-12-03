# booking

Booking lets someone outside the vault take a host's time on the host's terms.

- The terms are one row, the event type (`booking.event_type`): the hosts and their calendars, their weekly hours,
  the lengths offered, the step, the buffers, the notice, the booking window, the daily and weekly caps, the routing
  and the deposit terms. `booking.event_type.put` writes it.
- A page (`booking.page`) offers event types. `booking.page.publish` answers the page's token ONCE; the row keeps
  its digest. `booking.page.unpublish` takes the page back.
- `booking.slots` offers slots: the event type's hours less what `calendar.busy` says is busy, less live holds and
  confirmed bookings, inside the notice and the window, under the caps. A slot is two instants; no field of an
  event is shown.
- `booking.hold` holds one offered slot for `booking.hold.ttl_secs`. `booking.confirm` turns the hold into an
  event of `calendar` with the booking's claims on it, and answers a cancel token and a move token once.
- `booking.reschedule` moves the same event to another offered slot; `booking.cancel` cancels it.
- Zones: only hosts and visitors in `UTC` are served today; another zone is refused `booking.zone_not_served`.
