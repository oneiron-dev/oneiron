# skills

Skills are short texts (and small programs) an agent loads for a piece of work. This pack keeps each VERSION of a
skill as one row of Memory with its `SKILL.md` as the text, and says where the version stands: a candidate, in use,
replaced, archived, rejected or stale.

- `skills.find` gives the skills in use that fit a task's words: one line each. `skills.get` gives one whole text.
- `skills.load` records that a run was shown a version, by its exact hash. A run keeps reading the hash it named.
- `skills.save` writes a new version. A person's save is in use after the fit step; an agent's is a candidate that
  a person admits with `skills.admit`. A changed byte is a new version beside the old one. Code you save is in
  use at once and its receipt says `skills.code_not_tested_yet`, unless the Owner holds code
  (`skills.hold_code_until_its_tests_pass`; the core's own hold does not reach this pack yet): then it is a candidate.
- A save that another pack makes inside your act for one of its own verbs is in use only when it is clean: a need
  that the version in use does not name, or code, makes it a candidate, and so does a name marked protected. A skill
  file a pack ships in its own job is a candidate until a person admits it. Marking a skill protected, admitting a
  candidate and bringing back a stale skill are yours alone: another pack cannot do them on your word.
- `skills.revert` brings the earlier version back. `skills.archive` retires a version; nothing is deleted.
- A skill a model is trained by is improved in a campaign (`experiment.open`; the target's filler is `skills`, its
  thing the row of one version). Save a change with `skills.fork` and name the fork's row to `experiment.fork`. Then
  train a run by each version and test both with `train.test`, on the same held-out rows, by the same plan and with
  the campaign's id. Cut the campaign's cases from those held-out rows: `experiment.measure` and `experiment.confirm`
  score what the tests measured on them and run nothing again. An axis named `occupied_ms`, from the run, compares the
  machine time: a cheaper run stands higher.

A skill's text is data. It gives no power, and what it says of itself decides nothing.
