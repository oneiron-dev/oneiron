# skills

Skills are short texts (and small programs) an agent loads for a piece of work. This pack keeps each VERSION of a
skill as one row of Memory with its `SKILL.md` as the text, and says where the version stands: a candidate, in use,
replaced, archived, rejected or stale.

- `skills.find` gives the skills in use that fit a task's words: one line each. `skills.get` gives one whole text.
- `skills.load` records that a run was shown a version, by its exact hash. A run keeps reading the hash it named.
- `skills.save` writes a new version. A person's save is in use after the fit step; an agent's is a candidate that
  a person admits with `skills.admit`. A changed byte is a new version beside the old one.
- `skills.revert` brings the earlier version back. `skills.archive` retires a version; nothing is deleted.

A skill's text is data. It gives no power, and what it says of itself decides nothing.
