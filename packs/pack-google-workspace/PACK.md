# google: Google Workspace files, edited where they are

A person's Google file stays at Google. This pack gives an agent twelve typed tools for it, behind the port
`tools.module` of the pack `tools`: a caller never calls this pack; it calls `tools.call.read` for a read,
`tools.call.send` for a write, or `tools.call.destructive` for a batch that holds a destructive request, with the
name of one of these tools.

- Sheets: `spreadsheets.get`, `values.batchGet` (reads); `values.batchUpdate`, `spreadsheets.batchUpdate` (writes).
- Docs: `documents.get` (read); `documents.batchUpdate` (write).
- Slides: `presentations.get` (read); `presentations.batchUpdate` (write).
- Drive, read only: `changes.getStartPageToken`, `changes.list`, `files.get`, `files.export` (to a text format: plain text,
  Markdown, HTML, CSV, tab-separated values). A stored file's bytes and the PDF, Office and image formats wait until
  the port carries bytes.

A write is one batch and one read back of what it changed. The batch is never sent a second time by this pack: when
nobody can tell what became of it, the answer is "not known" and the read back or the Owner settles it.

A write into a Google file is treated as a send: a Google file may be shared, so what is written there may be shown
to people outside the vault whom this pack cannot see; every write asks.

A batch is classed by what it holds. A request that erases or overwrites more than it names (a delete, a
find-and-replace, a paste, a sort, an `updateCells` over a range), and every request kind this pack does not know,
makes the whole batch destructive; the preview names that request and says why.

The login is never in this pack's hands: the broker places it. Arguments are spelled as Google's REST fields are.
