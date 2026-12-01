# summary: summaries of a named span

Ask for the summary of a span (a session, a branch, an arc of sessions, a period, a set of notes) with
`summary.request`: name the span and a purpose, pass no text. The pack picks the records, reads them through your
view, asks the writer for the words and lands the summary only if every record is still as it was read
(`summary.landed`). A second request with nothing changed answers `summary.unchanged` and calls no writer. Read it
with `summary.read` (`stale` says a record it was written from was edited or is gone: ask again), see its state with
`summary.status` and what it was written from with `summary.covers`. `summary.keep` sets what the next composing
keeps first; `summary.edit` is your own version of the text: a person's edit is not replaced, and a later composing
waits beside it as a proposal.

- The writer's call may wait for an ask. A request that ends with `summary.writer_answer_not_kept` means: the writer
  WAS called once after the ask, its answer is kept nowhere and did not reach the request, and no summary landed.
  Do not ask again on your own: a new request calls the writer a second time and ends the same way for as long as
  the writer's call asks first. Say this to the person.
- `summary.withheld`: no summary of that span and purpose can be made for you, and the writer was not called. Its
  summary was withdrawn (Memory's restore brings it back), or one of its sources is not shown to you, or it was
  erased together with a record it was written from: then no summary of that span and purpose is made again.
- An arc reads the standing summaries of its sessions FOR THE ARC'S OWN PURPOSE and is refused
  (`summary.span_unknown`) while one is missing or its session changed since it landed: ask for each session's
  summary with the arc's purpose first. A period reads the standing arcs of its own purpose.
- `summary.level` names what is read for each kind of span. This build reads only the level its default names
  (session and branch: turns; arc: sessions; period: arcs; notes: notes); another value refuses every request of
  that kind of span with `summary.span_unknown`.
- A span whose records hold more than 4 MiB of text is refused with `summary.over_ceiling`: name a smaller span.
