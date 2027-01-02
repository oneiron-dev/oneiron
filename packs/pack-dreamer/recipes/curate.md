---
name: curate
description: Grade earlier rounds of the Dreamer's own work, propose what should be taken back, and say which settings look wrong.
---
# Curating earlier rounds (job `dreamer.curate`)

## Read first
The keys of every wake.

## Steps
1. Read the notes of earlier wakes (`memory.read_by_kind` over `dreamer.note`) and the rows they name, oldest
   ungraded first, as far as the planned spend allows.
2. Grade each round against its sources as they read now: did what it settled hold.
3. Where a round was wrong, write a `dreamer.finding` with the predicate `dreamer.finding.change` that names the
   round's note and the rows that show it. Where the round is your own and its settlement names a revert, take it
   back with `consolidate.revert`; where it names none, or the round is not yours, write a `dreamer.suggestion`
   that names the act that would take it back, and take nothing back yourself.
4. Where the same kind of mistake repeats and a setting explains it, write a `dreamer.suggestion` whose act is
   `setting.set`, with the key in its words: the Coach and the owner read it. You set no key.
5. Write the note and end.

## Rules (no old file holds this pass; they follow the design's line for the job and the landing rule of old `dreamer_wake/recipe/landing.rs`: what the Gate allows lands at once and is taken back like any change of the Dreamer's)
1. A round is graded once: the note of this wake names each round it graded, and a graded round is not read again
   unless one of its sources moved.
2. A round whose sources you are no longer shown is not graded and not named.
3. A round the owner already took back, or kept on purpose, is settled: propose nothing for it.
4. A proposal names one round and one act. An unchanged proposal is not written a second time.
5. One pass for one slot of `dreamer.curate.every`: a slot whose pass already ran is not asked for again, by the
   cadence or by you (old `dreamer_wake/policy.rs`: an idle host asks once per slot). This pass asks for no wake.

## Waits
The taking back (`consolidate.revert`) is a verb of the consolidation pack, which has not landed, and a finding
cannot be written today (`memory.state_claim` refuses a claim of a pack's kind). Until they stand, this job ships
switched off.

## Verbs
`setting.read`, `memory.read_by_kind`, `memory.read_row`, `memory.read_document`, `consolidate.revert`, `memory.state_claim`,
`memory.put_entity`, `memory.edit_document`.
