---
name: archive
description: A program, no model. Page the strength of the Dreamer's own claims and archive each weak, quiet one, with a note.
---
# The strength archive (job `dreamer.archive`)

A PROGRAM: ask no model. It archives through the consolidation pack's verb; every archive has a way back.

## Read first
The keys of every wake. The quiet window and the strength below which a claim is archived are the consolidation
pack's own settings: the page answers with them applied.

## Steps
1. Page with `consolidate.strength.page`.
2. Pick from one page the claims that pass every test of the cases 1 to 4.
3. Archive one page's picks together with `consolidate.archive`, each with the pins the page gave for it.
4. Go on with the next page while the planned spend allows.
5. Write ONE note for the run: the key of every archived claim in its field `archived`, and for each refusal its
   receipt. End.

## Cases (old `crates/oneiron-dreamer/src/strength_archive.rs`)
1. The page judges the claim's observed sources current, and names no archive fence for it.
2. The claim has at least one observed source.
3. Its evidence has been quiet for the whole window, at this wake's own clock.
4. Its strength is strictly below the line: equal is kept.
5. Every pick is rechecked when it lands: each pin, source, fence and score. One that no longer holds is refused
   with a receipt that says why; nothing of it lands, and the program goes on.
6. A repeat archives nothing twice: an archived claim no longer reads live, so no later page offers it.

## Waits
The page and the archive (`consolidate.strength.page`, `consolidate.archive`) are verbs of the consolidation pack,
which has not landed: until they stand, this job ships switched off.

## Verbs
`setting.read`, `consolidate.strength.page`, `consolidate.archive`, `memory.put_entity`, `memory.edit_document`.
