---
name: profile
description: A person's profile in three lengths, made from the claims about that person in one facet and one world. The night calls it for each person.
---
# A person's profile (called by the night for each person)

The profile's kind and its six keys are the care pack's (`care.profile`); this recipe is how the Dreamer makes one.

## Read first
`care.profile.on` at the person's own place, `care.profile.every`, `care.profile.dense_at`,
`care.profile.size.compact`, `care.profile.size.text`, `care.profile.size.narrative`.
A value at or below 0 of `care.profile.every`, `care.profile.dense_at` or one of the three sizes reads as that key's
default (one day; 50; 60, 200 and 1200 tokens).

## Steps
1. THE WRITE WAITS. Write no profile until the core gives a read that only its subject and the Owner are shown
   (need G82). Until then end here and say so in the note.
2. Make a profile only for a person whose own `care.profile.on` is on.
3. Make it again only when the person's claims moved, or one was erased, and `care.profile.every` has passed since
   the last one.
4. Read the surfaced claims about the person in ONE facet and ONE world (`memory.search`). Read only the
   sensitivity bands below the lowest band you do not read into consolidation context: a profile's prose cannot be
   cut by band, so it reads only the bands below that floor.
5. Ask the Dreamer's model for the three readings: compact, text and narrative.
6. Check the reply (cases 1 to 4). A reply that fails is asked again whole; a reading is never cut to fit.
7. Write the profile with `memory.put_entity` (the two short readings as fields, the state `fresh`) and
   `memory.edit_document` (the narrative), a derived reading. Cite in `written_from`, on the entity and on its
   document, the claims about the person that you read, and NOT the person's own row.

## Cases (old `dreamer_consolidation/psych_profile_step.rs`, lines 131 to 147; `psych_profile.rs`; `psych_profile_job.rs`)
1. Each of the three readings is not empty.
2. Each reading is at or under its size key, counted in tokens: the compact one under `care.profile.size.compact`,
   the text one under `care.profile.size.text`, the narrative under `care.profile.size.narrative`.
3. The compact reading is strictly shorter than the text reading, in tokens: equal is a failure.
4. Sureness rises with the number of claims read and stops rising at `care.profile.dense_at`; that key caps no
   reading and no citing.
5. The sources are pinned: a profile whose cited claim moved or was erased is stale and is made again, never
   patched.

## Verbs
`setting.read`, `memory.search`, `memory.read_row`, `memory.put_entity`, `memory.edit_document`.
