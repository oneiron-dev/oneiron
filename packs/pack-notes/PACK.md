# notes

A note is the working text of a person or an agent: free markdown about one or more things, kept apart from claims,
summaries and deliverables. Writing a note asks no model and waits for none.

Kinds that ship: `scratchpad` (one pad for each run; its lines are marked keep, scratch or pin), `observation`,
`handoff` (archived after 60 days), `research`, `reflection`, `diary` (the writer's own; another person reads it
only with a Grant and a stated reason, and the read leaves a record the author reads). A `brief` and every other
kind is registered with `notes.kind.register`.

Write with `notes.create`; find with `notes.find` and `notes.list`; read one note with `notes.brief.view`, which
shows each citation as it stands now for you. A note's text is one document of the core.
