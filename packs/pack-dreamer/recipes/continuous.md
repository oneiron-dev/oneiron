---
name: continuous
description: The wake after new turns. Read the best of what is owed a reading, decide whether it is new, and settle what it says.
---
# The continuous wake (job `dreamer.continuous`)

One wake follows new content. It reads the best of the owed list, checks whether the material is new, asks what
it says and settles the answers.

## Read first
`dreamer.continuous.after_turns`, and the keys of every wake (the Dreamer's definition).

## Steps
1. Page the owed list with `extract.owed.page`, best score first. The list and its cheap scores are the
   extraction's; which of it you read first, and how much, is this wake's. Take what the planned spend allows.
2. The surprise check (cases 1 to 8): decide whether this wake writes. When it does not, mark the repeats as read
   with `extract.owed.done` and go to step 6.
3. Ask of the spans, many in one call, with `extract.candidates`: is it new, of what kind, and how sure.
4. Hand the candidates to `consolidate.settle`. When it answered, mark their spans with `extract.owed.done`.
5. Hand the turns of an imported conversation among the spans to `dreamer.pass`, one conversation in one call, with
   the rows a finding could be about: it reads them, and it alone writes what it finds. A refusal of it is an
   answer: `dreamer.route_not_proved` means that no model on this machine is proved for private words.
6. Write the note and end. Owed spans that are left stay owed to the next occurrence of
   `dreamer.continuous.every`. Call `dispatch.wake` once, with the first of them as the cause, ONLY when all three
   hold: this wake settled at least one span, no craft call of this wake was refused, and this wake did not stop
   at its wrap time. Otherwise call no wake, and say in the note what is left (case 14).

## Cases (old `dreamer_wake/projector.rs`, `statement_material.rs`; `dreamer_consolidation/sieve_attempt.rs`, `sieve_decisions.rs`)
1. A turn a user wrote makes this wake due; an assistant's turn alone does not. The material of a turn is its
   statements: the final words only, of the turn's own author.
2. Compare statements by their words, lowercased, with formatting punctuation trimmed from the edges. A number is
   never changed by this: a sign, a currency, a unit, a percent and a leading decimal point stay.
3. Each statement carries its evidence class: a user's words are stated, an assistant's are generated. The
   assistant saying something does not make the user's saying it a repeat.
4. A paraphrase is new material. Only the same words are a repeat.
5. A turn is a repeat only when it says the whole statement set of the turn you last settled again, in the same
   partition. A subset, a return to an earlier value, or a value that was superseded since is new material.
6. Hold a turn as "settled" only once the round that read it has ended, and only while its words still read as
   they did. Every doubt counts as new: holding less never drops a reversal.
7. A window that carries no new statement writes nothing; its repeats are consumed as read. The wake itself is
   due after `dreamer.continuous.after_turns` new turns.
8. Otherwise the whole window is read: the new turns and the repeats beside them.
9. A span is asked once, however the wake is cut: mark it done only after its settlement answered, and never ask
   a span that is marked.
10. Each span gets three answers: is it new (yes or no), its kind (one of the extraction's span kinds), and how
    sure (a whole percent, 0 to 100). A span with an answer missing, or a sureness that is no whole percent, is
    unread: it stays owed and is asked again, never guessed. In a call over several spans every question belongs
    to one span: no two spans share a question or a label.
11. Which known thing a span names is not asked here: that is the question of entity resolution.
12. A refused or unfinished settlement ends the plan for its set with an error that names the set: no partial
    plan, no second try in this wake, no other way.
13. When the provider of a kept message deleted it, every claim drawn from it is judged again in one pass, and a
    claim drawn from a reopened claim is reopened too: expect them on the owed list again and settle them as new
    work.
14. A wake that settled nothing is not tried again sooner than the next occurrence of `dreamer.continuous.every`:
    that key is the wait before a rung is tried again (old `dreamer_wake/policy.rs`, the retry wait of a rung). A
    span that does not settle stays owed there and is never chased by a wake of your own.

## Verbs
`setting.read`, `extract.owed.page`, `extract.candidates`, `extract.owed.done`, `consolidate.settle`,
`dreamer.pass`, `memory.put_entity`, `memory.edit_document`, `dispatch.wake`.
