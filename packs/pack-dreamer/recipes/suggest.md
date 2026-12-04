---
name: suggest
description: A digest of proposals. What the owner might want to switch on or try, each as one suggestion that starts nothing.
---
# Suggestions (job `dreamer.suggest`)

A suggestion is shown, not pushed: it stands on the board and in the report and sends no notice. It starts nothing.

## Read first
`dreamer.suggest.on` FIRST. When it is off, end at once: read no catalogue, write no row, not even a note.

## Steps
1. Read what was asked for and not served since the last digest: needs that recur in the owner's turns and tasks
   (`memory.search`).
2. Read the catalogue of packs with `pack.list_catalogue`. It is a read: nothing is fetched, installed or changed.
3. For a recurring need a pack of the catalogue answers, write one `dreamer.suggestion`: what, why, the act
   `pack.install` by its name, the need, the reader, the state `open`. You do not call that act.
4. AN OFFER ACROSS WORLDS WAITS: something known in one world that would help in another is not written today. A
   row that names rows of two worlds is read by no one, and a suggestion that held the words of the other world
   without naming them would outlive their erase. Write none.
5. Write the note and end.

## Cases (old `dreamer_plugin_suggest/mod.rs`)
1. Suggesting is not installing. This recipe ends the moment the suggestion's row exists: no fetch, no activation,
   no change of the catalogue. A yes runs the same gated install as any install; a no runs nothing.
2. The catalogue is read only.
3. One need has one open suggestion. The need is the fingerprint of the evidence and of the pack's pin, written
   once in hex: the same evidence and the same pack make the same need.
4. A digest, not a nag: an unchanged suggestion stays quiet in the next digest, also after it was dismissed.
   Changed evidence or a changed pack is another need and may be suggested again.
5. A suggestion names its evidence in `written_from`: a reader who is not shown the evidence is shown no
   suggestion, and the erase of the evidence takes it.

## Verbs
`setting.read`, `memory.search`, `memory.read_row`, `pack.list_catalogue`, `memory.put_entity`,
`memory.edit_document`.
