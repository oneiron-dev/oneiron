# keepsake — custody and parent decisions

Install `keepsake` explicitly. Linking the pack leaves every vault inert until the Owner
installs it.

## Powers
- `keepsake.read` (included in the `Member` role preset): grants `keepsake.list`,
  `keepsake.read`, `keepsake.yes`, and `keepsake.no` at the covered place. A Member role
  requires a Grant covering the place, not merely a room roster entry.
- `keepsake.propose` (no role preset): grants `keepsake.propose` at the covered place.

## When is a model kept?
The risky vault setting `keepsake.parents_yes_required` defaults to `false`. Only the Owner
or someone with an Owner Grant naming the key can change it.

- By default a proposal keeps the model immediately, with no draft or implied agreements.
- When the setting is on, a proposal starts as a local draft with no agreements. Each parent
  must say yes once. The last yes verifies all parents' standing and file integrity, binds
  the blob to the kept record and removes the draft atomically. A no from any parent,
  even after their yes, ends the draft and releases its blob use. A pending draft follows
  these rules even if the setting is later turned off.
- After keep, parents can add decisions, including reversals, whenever the setting is off.
  They cannot change custody or the keep date. While the setting is on, voting is closed
  on all kept models.

## Verbs (direct authenticated person only, exact place)
- `keepsake.propose`: propose one copy of a GGUF v3 model file (`model.gguf`) for one or
  more distinct standing parents (humans or agents). Returns `kept` or `proposed`.
- `keepsake.yes` and `keepsake.no`: a named standing parent answers for themselves. Send
  `id` and `words` (use `""` for no words). The verb gives the answer; text is verbatim.
- `keepsake.list`: lists visible pending and kept entries strictly at the call place,
  sorted by id ascending, without decision history.
- `keepsake.read`: reads metadata and decision status for one visible entry strictly at
  the call place. `decisions` is in time order, then act id order. `agreed` lists parents
  whose last answer was yes; `words` is the last answer's text, or empty without answers.
  `settings_at_keep` is null while pending and the effective pack settings frozen at keep
  thereafter. Never returns file bytes or a loader handle.

## Custody & Erasure
- `keepsake.draft` stays on the proposing machine.
- `keepsake.kept` travels across machines, is written once at an absent id, and has no
  update or delete verb.
- The draft and kept tables bind lineage to all named `people.person` parent rows so ordinary departure
  leaves a kept model intact while erasing any parent purges the kept record and releases
  its unshared blob even with the pack switched off.
- Each subsequent answer travels as a separate `keepsake.decision` row sourced from its
  speaker. Erasing the kept record also removes its decisions.
