# summary: summaries of a named span

Ask for the summary of a span (a session, a branch, an arc of sessions, a period, a set of notes) with
`summary.request`: name the span and a purpose, pass no text. The pack picks the records, reads them through your
view, asks the writer for the words and lands the summary only if every record is still as it was read
(`summary.landed`). A second request with nothing changed answers `summary.unchanged` and calls no writer. Read it
with `summary.read` (`stale` says a record it was written from was edited or is gone: ask again), see its state with
`summary.status` and what it was written from with `summary.covers`. `summary.keep` sets what the next composing
keeps first; `summary.edit` is your own version of the text: a person's edit is not replaced, and a later composing
waits beside it as a proposal.

- The writer's call may wait for an ask: the request then waits, and after the Owner's yes the writer is called once
  and its answer is handed once to the request, which lands the summary. `summary.writer_answer_not_kept` means: the
  writer WAS called once after the ask and its answer, kept nowhere, went to an earlier run of the request; no
  summary landed from this one. `summary.no_writer` whose sentence begins `model.not_confirmed` means the writer's
  call may have been made. In both cases do not ask again on your own; say this to the person.
- `summary.withheld`: no summary of that span and purpose can be made for you, and the writer was not called. Its
  summary was withdrawn (Memory's restore brings it back), or one of its sources is not shown to you, or it was
  erased together with a record it was written from: then no summary of that span and purpose is made again.
- An arc reads the standing summaries of its sessions FOR THE ARC'S OWN PURPOSE and is refused
  (`summary.span_unknown`) while one is missing or its session changed since it landed: ask for each session's
  summary with the arc's purpose first. A period reads the standing arcs of its own purpose.
- A period is refused (`summary.span_unknown`) while an arc in it is stale (a session below the arc changed, or
  that session's summary was made again): ask for the session's summary, then the arc's, then the period's. A
  period takes an arc by the moment the arc's summary was last WRITTEN: a keep line, an edit or a new composing of
  the arc moves it into the period of that moment.
- `summary.edit` by an agent, a pack or a machine is refused with `summary.persons_edit_stands` while a person's
  edit stands; before one, its text is replaced by the next composing. Beside a person's edit a new composing
  writes the summary's list of covers anew: `stale` and `summary.covers` then speak of the records the PROPOSAL
  was written from, not of those the person wrote their text from. An edit's text is at most 4 MiB.
- `summary.keep` on a span with no summary makes a summary with no text that holds the keep line. A second keep
  replaces the line; it does not take that summary away (`summary.withdraw` does).
- `summary.no_writer` begins with the word the writer's call was refused with, or says that the writer answered
  and its reply did not read (that call was made).
- `summary.level` names what is read for each kind of span. This build reads only the level its default names
  (session and branch: turns; arc: sessions; period: arcs; notes: notes); another value refuses every request of
  that kind of span with `summary.span_unknown`.
- A span whose records hold more than 4 MiB of text is refused with `summary.over_ceiling`: name a smaller span.
