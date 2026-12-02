# calendar

Calendar keeps events: one kind, whether an event was found in talk, made by hand or read from a calendar
service. Use `calendar.event.put` to write an event (name its origin), `calendar.read` to read one,
`calendar.occurrences`, `calendar.titles` and `calendar.busy` for what lies in a window (each answers in the zone
you name), and `calendar.import` for calendar text. No verb of this build sends an invitation yet.
