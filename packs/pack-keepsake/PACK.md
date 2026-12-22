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
  `settings_at_keep` is null while pending and records all effective settings at the
  actual keep, including the copy and parent erase settings. `copies` lists each answered release (`who`, `at`) by time then act id,
  including repeats, or `[]` while pending. Never returns file bytes or a loader handle.
- `keepsake.parent_copy` and `keepsake.copy`: send just the `id` of a kept model. The
  answer pairs its full `record` (as in `keepsake.read`, including this release) with
  `bytes` (the entire file, verified against its recorded size, digest and GGUF header).
  A draft cannot be copied. The file goes directly to the caller.

The risky vault setting `keepsake.no_parent_copy` defaults to `false`. When it is on,
`keepsake.parent_copy` is unavailable, even for an earlier keep. This setting is checked
at release, not decided by the snapshot at keep. It does not restrict `keepsake.copy`.

## Custody & Erasure
- `keepsake.draft` stays on the proposing machine. Erasing any parent or the keeper
  takes the pending draft and releases its file. A separate keeper never votes.
- `keepsake.kept` travels, is written once, and has no update or delete verb. Anyone
  in the place within the allowed history and band can see the model row. It contains
  the original `parent_count`, not people's identities, the display name or answers.
- The risky vault setting `keepsake.parent_erase_takes_it` defaults to `false`.
  By default erasing a parent leaves the kept model and file intact, even after the
  last parent. When on at immediate keep or the final yes, erasing any parent takes
  the model too. Later changes affect only future keeps. Both rules work even with
  the pack off. Ordinary departure does not erase anything.
- Private `keepsake.decision` parts travel with the model. Each person has one link,
  including their initial yes if any, and each later answer has its own part. Erasing
  a person removes their link and words. `parents` lists only visible surviving links;
  only those parents can vote or use the parent copy route. If the keeper's link is
  unavailable, `name`, `made` and `keeper` are null. A gap does not say why.
- An Owner erase of the model takes all its parts and releases its file. A shared
  file remains until the last use goes.
- The Gate records each answered copy in the private travelling `keepsake.copy_record`
  table by act, with the verb, proved caller acting for self, time and id-only request.
  The log contains no answer bytes. A refusal leaves no copy entry. Erasing the model
  in the vault does not recall a pair already saved by the caller.
