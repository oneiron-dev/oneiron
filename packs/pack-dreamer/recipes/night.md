---
name: night
description: The night's wake. One child run for each thing and each project, their proposals merged, links proposed after, notes reviewed, and each person's profile and about lines made again where their facts moved.
---
# The night (job `dreamer.night`)

## Read first
`dreamer.night.spans`, `dreamer.night.partitions`, `dreamer.child.reserve`, and the keys of every wake.

## Steps
1. Page the owed list with `extract.owed.page` and take at most `dreamer.night.spans` spans, best first. The rest
   stays owed.
2. Group the spans by thing (cases 1 to 6) into at most `dreamer.night.partitions` child runs, one for each thing
   in each project it is read in. Start each with `dispatch.spawn`, giving it `dreamer.child.reserve` units.
3. When the children have returned, merge their proposals with `consolidate.settle`, then mark the spans with
   `extract.owed.done`.
4. Links across the children (cases 7 to 10).
5. The review of notes (cases 11 to 15).
6. For each person whose claims moved since their last profile: follow the file `recipes/profile.md`.
7. The about lines (cases 16 to 20).
8. The backstop for the summaries of arcs (cases 21 to 23).
9. Write the note and end. Work left is owed to the next night (`dreamer.night.every`). When a child did not
   return, call `dispatch.wake` once, with its first owed span as the cause, ONLY when all three hold: this wake
   settled at least one span, no craft call of this wake was refused, and this wake did not stop at its wrap
   time. Otherwise call no wake, and say in the note what is left.

## Cases: the night's things (old `dreamer_wake/nightly.rs`, `nightly/things.rs`)
1. A thing is: a world, a facet, a private audience, and the entity a span's reading bound; else the topic an
   unbound name span names; else the structural topic of its partition. No conversation is in the key: a thing may
   span conversations.
2. Private threads whose whole current audiences name the same live person share a thing; unresolved or group
   audiences stay one thing for each thread.
3. Each span is its own bound entity's: a turn whose spans bind several entities lands in each of their things.
4. An unbound span rides with its turn's highest scored bound entity, else with its own topic, else with its
   turn's highest scored topic. A turn that binds no entity and names no topic is its partition's structural topic's.
5. Each thing is one child for each project it is read in, and each child lists its own project's priors. What a
   planned turn may be read beside is the view's: put no row before a child that its readers are not shown.
6. The plan is made once, before the first child starts: the children and the remainder are named together, and
   the night is done only when its last child returned.

## Cases: links across one night's children (old `dreamer_consolidation/nightly_links.rs`, `nightly_links/pairs.rs`)
7. Links are proposals only. A pair is two proposals that came from two DIFFERENT children, that the same readers
   are shown (never a wider group), and whose exact identities differ: two of one identity are the merge's own
   work. Judge EVERY such pair, many in one call: none is ranked, sampled, cut by a threshold or skipped.
8. One question for each pair, with three fixed answers: the same thing, not the same, or unresolved; each claim's
   value is put whole. No answer, an answer still waiting and any other answer leave the pair unresolved. A
   same-as verdict is written as a `dreamer.suggestion` whose act is the identity move of Memory; you do not apply
   it. Applying it is the owner's, or his standing Grant's.
9. Every verdict is kept in the note, with the two proposals and the children they came from: same-as, no link,
   and unresolved too.
10. The night settles without its links: nothing the merge or the children wrote waits on them. No link widens who
    reads either side.

## Cases: the review of notes (old `dreamer_consolidation/note_review.rs`, `note_classification.rs`, `note_topics.rs`)
11. Page the notes owed a review with `notes.review.next`, 32 at a time, oldest first. A review cut by the wrap
    time goes on at the page where it stopped.
12. Class each note with one verdict: extract (the note grounded at least one belief), skip (nothing in it is
    worth keeping) or promote (the note itself matters to keep), with its importance and its topic. Ask the
    extraction's question over the one note and read its importance and topic beside the candidates.
13. A note promotes at an importance of 0.75 or more.
14. A sealed pad's lines marked to keep that no belief cites after its first review are asked for once more, and
    only once, while the pad's text is unchanged.
15. Record each verdict with `notes.review.record`, naming the version of the text you read. A note whose text is
    unchanged since its last review is not read again; one that changed is owed again. A step that was asked and
    answered is not asked again when the wake is taken again. The note's topic is recorded once, with its verdict;
    the summary of a topic's notes is asked of `summary.request`.

## Cases: a person's about lines (old `dreamer_consolidation/person_about.rs`)
16. One line for each person for each sensitivity band, written from only the facts at or below that band.
17. Ask again only when the person's facts moved since the last request, and once for each band whose facts differ
    from the band below it.
18. Read the facts again before the write; all lines of one person land in one write.
19. A reader is shown the stored line of the highest band at or below the reader's ceiling; no model runs when it
    is drawn.
20. A claim written about the person, or one of its facts dropped, hides the lines at once until the next pass
    writes them again: write no line from facts you did not read in this pass.

## Cases: the backstop for arcs (old `dreamer_wake/arc_backstop.rs`, `night_step.rs`)
21. The night is the backstop only: ask `summary.request` for each arc that is stale, owed, or has waited one
    night's cadence since its first change that no summary holds yet.
22. One sweep serves both: an arc whose earlier request failed is asked again, and one that fell out of the list
    is found again by the sweep.
23. A night the owner asked for by hand does what a night at its cadence does, beneath the one wake it answers
    with: there is no second way to run a night.

## Waits
The merge (`consolidate.settle`), the review of notes (`notes.review.next`, `notes.review.record`) and a child run
(`dispatch.spawn`) are verbs of packs that have not landed. No verb serves the read of a thread's audience (case
2), and no kind and no verb take a person's about lines (cases 16 to 20). Until they stand, this job ships
switched off.

## Verbs
`setting.read`, `extract.owed.page`, `extract.owed.done`, `dispatch.spawn`, `dispatch.wake`, `consolidate.settle`,
`notes.review.next`, `notes.review.record`, `summary.request`, `memory.search`, `memory.read_row`,
`memory.put_entity`, `memory.edit_document`.
