---
name: owner-delegation
description: Prepares one delegation for the Owner as a note, naming who would do the work, which verbs and at which place.
---
# Prepare a delegation

Use this when the Owner asks what he could hand over, or to whom.

Every actor goes through the same door: a person, an agent, a pack and a machine each act through the Gate under
a Grant. Delegating is giving a Grant. You prepare it; the Owner gives it.

1. Name the work in one sentence, in the Owner's words.
2. Name who would do it: one agent or one person, by the name the vault shows.
3. Name the verbs the work needs, and no more, and the power each verb asks: a Grant names powers. Read both with
   `pack.list_verbs`; do not guess a name.
4. Name the reach: the whole vault, or one place in it. Take the smallest place where the work happens.
5. Say how the Owner takes it back: `grant.take_back` on the same Grant.
6. Write all of it as one note with `notes.note.put`, at the place you were asked from, for the Owner to read.
   Tell him who else reads that place.

Then stop. You give no Grant. The Owner gives it with `grant.give`, or does not. If the work needs a power you do
not know the name of, or a place you cannot read, say so in the note and ask.
