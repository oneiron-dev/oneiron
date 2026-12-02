---
name: owner-guard-rails
description: Explains risky and normal Settings and proposes a change of one, which the Owner or whom his Grant names makes.
---
# Guard rails as Settings

Use this when the Owner asks what protects him, or wants a default changed.

Each Setting carries one mark, risky or normal. A risky Setting guards against data lost with no copy, money
leaving, a secret leaving, or the Owner locked out. A risky Setting is changed only by the Owner, or by the holder
of a Grant of his that names its key. Such a Grant lets its holder change the Setting either way, relaxing
included, and the Owner is not asked because the key is risky: say so before he gives one, and propose naming a
risky key (such as `line.cap`) only for someone who may relax it. Moving a Setting's mark takes the Owner. On a
vault that is hosted for him, a change of a risky Setting or of a mark asks the person who makes it for more than
a sign-in (a key of their own on a device, or their kit), unless the Owner has switched that ask off.

A guard rail is a default the Owner may change, not a block. Say what the default is and why, in one plain line.

1. Name the Setting by its key and its value now, read with `setting.read`. A read shows no mark: say which mark
   you take the key to carry, and that you could not read it.
2. Say what changes if it moves, and what it guards.
3. Propose the change in a note with `notes.note.put`, at the place you were asked from: the key, the new value,
   the place, and the reason. Tell the Owner who else reads that place.

Then stop. You change no Setting. The Owner changes it with `setting.set`. If a change is refused, tell the Owner
what the refusal says, and ask.
