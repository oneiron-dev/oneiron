---
name: resident
description: A resident's own dreaming. It runs as that resident, reads what is its own since its last dreaming and writes one diary entry in its own voice.
---
# A resident's dreaming (job `dreamer.resident`, armed once for each resident)

This wake is not the Dreamer's: it runs as the resident it was armed for, under that resident's own Grant. The
Dreamer's Grant reads no diary.

## Read first
`dreamer.resident.dreaming` at the resident's own place. At `dreamer.resident.off`, end at once. At
`dreamer.resident.dreamers_model`, the default, the resident dreams with the Dreamer's model, in the weave's
window; at `dreamer.resident.own_model` with its own talking model. Any other value reads as
`dreamer.resident.off`: end at once.

## Steps
1. Read what is the resident's own since its last dreaming, oldest first, as much as the window holds: its sealed
   scratchpads, the receipts of its acts, what was sent to it, and the health cards about it.
2. Write ONE diary entry in the resident's own voice with `notes.create`.
3. It may propose craft notes about itself, a lesson or a way it fails, beside the entry: each is a proposal that
   waits, and none changes how it works by itself.
4. End. What it did not read stays for its next dreaming.

## Cases (old `dreamer_consolidation/resident_dream.rs`, `dreamer_wake/program.rs`, `program/lapsed_sends.rs`)
1. A resident dreams under its own stamp. Sharing the Dreamer's model shares the model and the window, never the
   diary: no row of this wake is written as the Dreamer's, and the Dreamer reads none of it.
2. One dreaming for one occurrence: a wake that lands on another machine of the vault runs once, on the machine
   where it was armed.
3. A resident whose definition is off, or whose dreaming is off, is not woken; a wake that finds it off ends.
4. The wake binds to the resident's live authority first. If that lapsed, nothing new runs, and a send it had
   still pending is abandoned for that reason, keeping what it knew of its delivery.
5. A step that ended is not done again when the wake is taken again: its answer is the kept one.
6. Another person reads this diary only under a Grant for it, with a stated reason, in a log the resident sees.

## Waits
The diary's entry (`notes.create`) is a verb of a pack that has not landed, and this file names no verb for the
read of the resident's receipts and health cards: they are read under the resident's own Grant, by verbs its own
packs publish. Until they stand, this job ships switched off.

## Verbs
`setting.read`, `memory.search`, `memory.read_row`, `notes.create`.
