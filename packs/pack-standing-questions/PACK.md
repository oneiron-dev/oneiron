# standq: standing questions

A person or an agent keeps a typed question as a row and asks it of every unit of a set. Each version of a question
fixes its words, its answer type, its criteria (yes if all, no if any, not a reason to say no), its units and its
binding; an edit writes a new version. `standq.ask` asks each unit once through the core's typed decision; a unit
that could not be evaluated lands nothing and is never counted as a no. The job `standq.refresh` asks a question
again when it is due, unless it is paused or ended. When a binding names a later fact, each answer gets a window; a
fact inside it writes one label, and a window that closes with no fact writes a label only when the binding says what
silence means. `standq.labels` reads the labels page by page; `typed-judgments` fits on them.
