# keepsake — custody and unanimous parent consent

Install `keepsake` explicitly. Linking the pack leaves every vault inert until the Owner
installs it.

## Powers
- `keepsake.read` (included in the `Member` role preset): grants `keepsake.list`,
  `keepsake.read`, `keepsake.yes`, and `keepsake.no` at the covered place. A Member role
  requires a Grant covering the place, not merely a room roster entry.
- `keepsake.propose` (no role preset): grants `keepsake.propose` at the covered place.

## Verbs (direct authenticated person only, exact place)
- `keepsake.propose`: propose keeping one copy of a GGUF v3 model file (`model.gguf`) for
  one or more distinct standing parents (humans or agents). Always creates a local-only
  pending proposal (`state: proposed`) with no implicit proposer agreement.
- `keepsake.yes`: a named standing parent records their own agreement using the exact
  fixed consent sentence. When the final missing parent agrees, the pack verifies standing
  and file integrity, promotes the record to the travelling `keepsake.kept` table with the
  blob bound to it, and deletes the pending draft atomically.
- `keepsake.no`: any named standing parent while pending (even after a prior yes) ends the
  proposal by deleting the pending draft and releasing its blob use (`state: ended`).
- `keepsake.list`: lists visible pending and kept entries strictly at the call place,
  sorted by id ascending.
- `keepsake.read`: reads metadata and decision status for one visible entry strictly at
  the call place. Never returns file bytes or a loader handle.

## Custody & Erasure
- `keepsake.draft` stays on the proposing machine.
- `keepsake.kept` travels across machines, is written once at an absent id, and has no
  update or delete verb.
- Both tables bind lineage to all named `people.person` parent rows so ordinary departure
  leaves a kept model intact while erasing any parent purges the kept record and releases
  its unshared blob even with the pack switched off.
