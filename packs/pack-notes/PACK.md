# notes

A note is the working text of a person or an agent: free markdown about one or more things, kept apart from claims,
summaries and deliverables. Writing a note asks no model and waits for none.

Kinds that ship: `scratchpad` (one pad for each run; its lines are marked keep, scratch or pin), `observation`,
`handoff` (archived after 60 days), `research`, `reflection`, `diary` (kept from the Dreamer). A `brief` and every
other kind is registered with `notes.kind.register`.

Every kind ships open: whoever reads the place of a note reads the note. A note is private where its writer locks it,
at its birth, with the override `level: writer_only`: no list, no search and no view then gives it to another. The
vault's Owner opens a locked note with `notes.diary.read` and owes no reason. No open of a note, locked or not, leaves
a record.

Write with `notes.create`: `kind`, `title` and `text` make a note, every other field may be left out. Write a note's
whole text anew with `notes.edit`, which takes the note's id and the new text; its kind, title and tags stay, and a
sealed or an archived note is not edited. Find with `notes.find`, whose every hit shows a short excerpt around the
words you asked for, and with `notes.list`, which leaves out the notes the Engine keeps of its own starts unless you
ask for their tag (`start-map` or `start-mark-ended`). Read one note with `notes.brief.view`, which shows each citation
as it stands now for you. A note's text is one document of the core.
