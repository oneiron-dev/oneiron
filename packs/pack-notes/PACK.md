# notes

A note is the working text of a person or an agent: free markdown about one or more things, kept apart from claims,
summaries and deliverables. Writing a note asks no model and waits for none.

Kinds that ship: `scratchpad` (one pad for each run; its lines are marked keep, scratch or pin), `observation`,
`handoff` (archived after 60 days), `research`, `reflection`, `diary` (kept from the Dreamer), `conduct` (rules of
conduct; sealed only by `notes.approve`). A `brief` and every other kind is registered with `notes.kind.register`.

Every kind ships open: whoever reads the place of a note reads the note. A note is private where its writer locks it,
at its birth, with the override `level: writer_only`: no list, no search and no view then gives it to another. The
vault's Owner opens a locked note with `notes.diary.read` and owes no reason. That open is not recorded as the pack
ships. With the Setting `notes.locked_access_log` on, each open of a LOCKED note by another than its writer leaves
one record (who, which note, when, the reason where one was given), which the writer reads with `notes.diary.reads`
and clears with `notes.diary.clear_reads`. A read of a note nobody locked, and a writer's of their own, leave none.

Write with `notes.create`: `kind`, `title` and `text` make a note, every other field may be left out. Write a note's
whole text anew with `notes.edit`, which takes the note's id and the new text; its kind, title and tags stay, and a
sealed or an archived note is not edited. Find with `notes.find`, whose every hit shows a short excerpt around the
words you asked for, and with `notes.list`, which leaves out the notes the Engine keeps of its own starts unless you
ask for their tag (`start-map` or `start-mark-ended`). Read one note with `notes.brief.view`, which shows each citation
as it stands now for you. A note's text is one document of the core.

Work on one passage together with `notes.edit_request` and `notes.suggest`. A request asks one live agent about the
passage, either for the change itself (`Direct`: both sides hold `notes.edit`) or for a suggestion (`Suggest`); the
agent answers with `notes.edit_request.apply`, `notes.suggest` or, in words alone, `notes.edit_request.answer`. Who
edits the note makes a suggested change with `notes.suggestion.accept` or lets it go with `notes.suggestion.reject`;
its writer takes it back with `notes.suggestion.withdraw`. A passage is named by its characters: it is found again
after any edit beside it, and once its own words changed the change is refused (`notes.suggestion_stale`) and nothing
is written. An archive, a seal and an approval close every open request. `notes.head.read` tells a page where a note,
its requests and its suggestions stand, with no word of them.
