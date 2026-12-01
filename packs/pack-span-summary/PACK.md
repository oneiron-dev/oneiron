# summary: summaries of a named span

Ask for the summary of a span (a session, a branch, an arc of sessions, a period, a set of notes) with
`summary.request`: name the span and a purpose, pass no text. The pack picks the records, reads them through your
view, asks the writer for the words and lands the summary only if every record is still as it was read. A second
request with nothing changed answers `summary.unchanged`. Read it with `summary.read`, see its state with
`summary.status` and what it was written from with `summary.covers`. `summary.keep` sets what the next composing
keeps first; `summary.edit` is your own version of the text, which a later composing does not replace.
