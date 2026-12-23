# keepsake — custody, parent decisions, copies, talk, archive and delete

Install `keepsake` explicitly. Linking the pack leaves every vault inert until the Owner
installs it.

## Powers
- `keepsake.read` (included in the `Member` role preset): grants `keepsake.list`,
  `keepsake.read`, `keepsake.yes`, `keepsake.no`, and `keepsake.parent_copy` at the covered
  place. A Member role requires a Grant covering the place, not merely a room roster entry.
  Only a named parent can use `keepsake.parent_copy`, while still in and acting for self.
- `keepsake.copy` (no role preset): an explicit Grant allows a copy at the covered place
  without being a named parent.
- `keepsake.talk` (included in the `Member` role preset): grants `keepsake.talk` at the
  covered place. A room roster entry alone does not, and neither does being a parent.
- `keepsake.propose` (included in the `Member` role preset): grants `keepsake.propose` at the
  covered place. To name a training run in it (below) you also need the `train` pack's power
  `train.result.file` there, which is in no role preset.
- `keepsake.archive`, `keepsake.restore` and `keepsake.delete` (no role preset): three
  separate powers, each granting the verb of its own name at the covered place and neither
  of the other two.

The pack asks the Owner for one power of its own, `train.result.file`. It uses it only to read
the run that a proposal names.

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
  more distinct standing parents (humans or agents). Returns `kept` or `proposed`. It can
  name a training run in place of the file, and carry a stated training (both below).
- `keepsake.yes` and `keepsake.no`: a named standing parent answers for themselves. Send
  `id` and `words` (use `""` for no words). The verb gives the answer; text is verbatim.
- `keepsake.list`: lists visible entries strictly at the call place, sorted by id
  ascending, without decision history. `{}` or `{"archived": false}` selects pending and
  active kept entries, `{"archived": true}` archived ones only.
- `keepsake.read`: reads metadata and decision status for one visible entry strictly at
  the call place. `decisions` is in time order, then act id order. `agreed` lists parents
  whose last answer was yes; `words` is the last answer's text, or empty without answers.
  `settings_at_keep` is null while pending and records the effective settings at the
  actual keep, including the copy and parent erase settings but not `keepsake.no_delete`
  or the two talk limits, which a keep does not freeze. `copies` lists each answered
  release (`who`, `at`) by time then act id, including repeats, or `[]` while pending.
  `stated` is the keeper's stated training or null. `run_link` is the training run the model
  came from, or null for an uploaded file. `archived` is always `false` while pending. Never
  returns file bytes or a loader handle.
- `keepsake.parent_copy` and `keepsake.copy`: send just the `id` of a kept model. The
  answer pairs its full `record` (as in `keepsake.read`, including this release) with
  `bytes` (the entire file, verified against its recorded size, digest and GGUF header).
  A draft or an archived model cannot be copied. The file goes directly to the caller.
- `keepsake.archive`, `keepsake.restore` and `keepsake.delete`: send just the `id` of a kept
  model. The answer is the same `id`. A draft is refused; a parent's no ends it.
- `keepsake.talk`: lets an active kept model continue a text (see Talk below).

The risky vault setting `keepsake.no_parent_copy` defaults to `false`. When it is on,
`keepsake.parent_copy` is unavailable, even for an earlier keep. This setting is checked
at release, not decided by the snapshot at keep. It does not restrict `keepsake.copy`.

## From a training run
A model trained in this vault can be kept without sending its file. `run` on `keepsake.propose`
is optional: leave it out, or send null, to upload a file. Otherwise it is the id of a run of the
`train` pack that you started at this same place and whose result was taken (`train.take`). The
result's `model.gguf` is kept, under the same checks as an uploaded file.

The run says what the file is, so send every other word for it empty: `corpus_hash` and
`file.hash` are 64 zeros, `items` and `file.size` are `0`, `file.name` is `""` and `file.bytes` is
`[]`. Anything else there is `keepsake.invalid`. `keepsake.read` and the `record` of a copy then
give the hash of the part the run trained on as `corpus_hash`, its number of rows as `items`, and
`run_link`, which has these fields:

- `run`: the id of the run.
- `result_pin`: the digest of the run's whole result, `checkpoint` in `train.read`.
- `foreign_source`: `true` when words that are not the run starter's own joined in its data set.

Nobody can state a `run_link`; it is only ever read from the run. The kept model is a copy of its
own, so discarding the run later changes neither the model nor the link. When the run cannot be
used, the refusal is the `train` pack's own. Without that pack, or without the power, it is the
Gate's own, and everything else here works as before. The answer to such a proposal is given
once: the same call sent again is told that it is done, and `keepsake.list` shows the model.

## Stated training
The keeper can say how the model was trained. `stated` on `keepsake.propose` is optional:
leave it out, or send null, to state nothing. Otherwise it has these fields and no others:

- `base`: `"from_scratch"`, or `{"named": {"name": ..., "revision_or_hash": ...}}`.
- `recipe`, `training_settings`, `trainer_revision` and `ran_on`: free text, `""` for nothing.
- `seed`: a whole number. Leave it out, or send null, for no stated seed. `0` is a stated seed.

It is the keeper's word, kept verbatim. The pack does not check it, look up the base or run
the recipe, and it changes nothing about which files are accepted. `keepsake.read` and the
`record` of a copy return it. `keepsake.list` never does.

The vault setting `keepsake.stated_bytes` (not set by default, not risky) is the most UTF-8 bytes
that all its texts may hold together. While it is not set they may be of any length. Zero or
less allows only empty texts. A longer one is refused when proposed, before the file is stored.
A later change to the setting does not affect a draft or a kept model that already has a stated
training. `settings_at_keep` always records the limit in force at the keep, or that none was
set, even when nothing is stated.

## Talk
`keepsake.talk` hands the model's whole verified file and your text to the model slot of this
vault, and answers `{"id": ..., "branches": [...]}`. Send all of these fields:

- `id`: an active kept model at the call place.
- `text`: what every branch continues, used exactly as sent. It can be empty.
- `temperature`: 0 or more. `top_k`: 0 turns it off. `top_p`: above 0 and at most 1.
- `max_output_tokens`: the most tokens in each branch, at least 1.
- `n`: how many branches, at least 1.
- `seed`: 0 to 4294967294, for the first branch. Each later branch takes the next number, and
  0 comes after 4294967294.

Each branch has its `seed`, the `text` the model added and `finish`, which is `"stop"` when the
model ended it or `"length"` at `max_output_tokens`. Two branches can say the same. The answer
holds all `n` branches in order. Otherwise there is one refusal and no branch.

- The vault settings `keepsake.max_branches` (default `8`) and `keepsake.max_output_tokens`
  (default `256`, for each branch) are not risky. They are checked at each talk, not frozen
  at keep. A request for more is `keepsake.invalid`, never cut down to fit. Zero for either
  setting turns talk off: `keepsake.unavailable`.
- Nothing you send or get back is stored. The ordinary receipt says who talked, where and when.
  It names neither the kept model nor the text.
- Talk needs the `model` pack, and a host that fills its operation `model.slot.continue`. Where
  one is missing you get the Gate's own refusal, and everything else here works as before.
- `keepsake.cannot_continue` means the model failed or its answer was not whole. It never says
  more, and nothing is tried again.

## Archive, restore & delete
- Archive and restore undo each other. They change one bit of the model's record. The id,
  place, parts, file and settings at keep stay as they are. Asking for the state a model
  already has succeeds and writes nothing.
- An archived model can still be read, and its parents can still answer yes or no. Its file
  is given to nobody: every use answers `keepsake.unavailable` before the file is opened.
  Restore makes the same bytes available again at once.
- Archive and restore keep the parent erase choice frozen at keep, whatever the setting says
  now. Where erasing a parent takes the model, they first check that the records of all its
  parents still exist. If that cannot be shown, they refuse and change nothing.
- Delete is one way, and no copy is kept. One commit takes the model, active or archived,
  with all its remaining parts, and releases its use of the file. If any part is out of the
  caller's reach, nothing is deleted.
- The risky vault setting `keepsake.no_delete` defaults to `false`. While it is on,
  `keepsake.delete` is unavailable for every kept model. It is checked at each delete, not
  frozen at keep. It does not restrict archive, restore, ending a draft or an Owner erase.

## Custody & Erasure
- `keepsake.draft` stays on the proposing machine. Erasing any parent or the keeper
  takes the pending draft and releases its file. A separate keeper never votes.
- `keepsake.kept` travels. After the keep only its archive bit changes. Anyone
  in the place within the allowed history and band can see the model row. It contains
  the original `parent_count` and the run link, not people's identities, the display name or
  answers.
- The risky vault setting `keepsake.parent_erase_takes_it` defaults to `false`.
  By default erasing a parent leaves the kept model and file intact, even after the
  last parent. When on at immediate keep or the final yes, erasing any parent takes
  the model too. Later changes affect only future keeps. Both rules work even with
  the pack off. Ordinary departure does not erase anything.
- Private `keepsake.decision` parts travel with the model. Each person has one link,
  including their initial yes if any, and each later answer has its own part. Erasing
  a person removes their link and words. `parents` lists only visible surviving links;
  only those parents can vote or use the parent copy route. If the keeper's link is
  unavailable, `name`, `made`, `keeper` and `stated` are null. A gap does not say why.
- The stated training stands only in the keeper's own part (in the draft while pending).
  Erasing the keeper removes it. Erasing someone else leaves it on a model that survives.
- An Owner erase of the model, active or archived, takes all its parts and releases its
  file. After a delete or an erase, a shared file remains until the last use goes.
- The Gate records each answered copy in the private travelling `keepsake.copy_record`
  table by act, with the verb, proved caller acting for self, time and id-only request.
  The log contains no answer bytes. A refusal leaves no copy entry. Deleting or erasing the
  model in the vault does not recall a pair already saved by the caller.
