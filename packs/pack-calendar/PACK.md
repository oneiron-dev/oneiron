# calendar

Calendar keeps events: one kind, whether an event was found in talk, made by hand or read from a calendar
service. Use `calendar.event.put` to write an event (name its origin), `calendar.read` to read one,
`calendar.occurrences`, `calendar.titles` and `calendar.busy` for what lies in a window (each answers in the zone
you name), and `calendar.import` for calendar text. `calendar.push` writes one event to the calendar of an account that is
attached both ways (name the event's `version` as you read it and the revision the destination holds; its text
leaves at a tick after the push is committed, and `calendar.push.settle` looks up what the service then holds), and `calendar.invite.send` hands an invitation to mail as a draft with a calendar part and asks
mail to send it: both are sends, held by a Grant that names them, and mail asks its person before anything leaves.
