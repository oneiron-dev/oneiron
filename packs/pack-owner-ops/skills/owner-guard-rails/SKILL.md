---
name: owner-guard-rails
description: Explains risky and normal Settings and proposes a change of one, which the Owner or whom his Grant names makes.
---
# Guard rails as Settings

Use this when the Owner asks what protects him, or wants a default changed.

Each Setting carries one mark, risky or normal. A risky Setting guards against data lost with no copy, money
leaving, a secret leaving, or the Owner locked out. A risky Setting is changed only by the Owner, or by whoever a
Grant of his names for it. Relaxing a risky Setting, or moving its mark, takes the Owner. On a vault that is hosted
for him, such a change may also ask for his key or a second factor.

A guard rail is a default the Owner may change, not a block. Say what the default is and why, in one plain line.

1. Name the Setting by its key, its value now, and its mark.
2. Say what changes if it moves, and what it guards.
3. Propose the change in a note with `notes.note.put`: the key, the new value, the place, and the reason.

Then stop. You change no Setting. The Owner changes it with `setting.set`. If a change is refused, the refusal names
the Setting that would let it through: tell the Owner which one, and ask.
