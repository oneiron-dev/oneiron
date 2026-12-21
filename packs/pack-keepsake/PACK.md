# keepsake — custody, parent decisions and copies

Install `keepsake` explicitly. Linking the pack leaves every vault inert until the Owner
installs it.

## Powers
- `keepsake.read` (included in the `Member` role preset): grants `keepsake.list`,
  `keepsake.read`, `keepsake.yes`, `keepsake.no`, and `keepsake.parent_copy` at the covered
  place. A Member role requires a Grant covering the place, not merely a room roster entry.
  Only a named parent can use `keepsake.parent_copy`, while still in and acting for self.
- `keepsake.copy` (no role preset): an explicit Grant allows a copy at the covered place
  without being a named parent.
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
  `settings_at_keep` is null while pending and records the parent decision policy at keep
  thereafter. `copies` lists each answered release (`who`, `at`) by time then act id,
  including repeats, or `[]` while pending. Never returns file bytes or a loader handle.
- `keepsake.parent_copy` and `keepsake.copy`: send just the `id` of a kept model. The
  answer pairs its full `record` (as in `keepsake.read`, including this release) with
  `bytes` (the entire file, verified against its recorded size, digest and GGUF header).
  A draft cannot be copied. The file goes directly to the caller.

The risky vault setting `keepsake.no_parent_copy` defaults to `false`. When it is on,
`keepsake.parent_copy` is unavailable, even for an earlier keep. This setting is checked
at release, not frozen at keep. It does not restrict `keepsake.copy`.

## Custody & Erasure
- `keepsake.draft` stays on the proposing machine.
- `keepsake.kept` travels across machines, is written once at an absent id, and has no
  update or delete verb.
- The draft and kept tables bind lineage to all named `people.person` parent rows so ordinary departure
  leaves a kept model intact while erasing any parent purges the kept record and releases
  its unshared blob even with the pack switched off.
- Each subsequent answer travels as a separate `keepsake.decision` row sourced from its
  speaker. Erasing the kept record also removes its decisions.
- The Gate records each answered copy in the private travelling `keepsake.copy_record`
  table by act, with the verb, proved caller acting for self, time and id-only request.
  The log contains no answer bytes. A refusal leaves no copy entry. Erasing the model
  in the vault does not recall a pair already saved by the caller.
