---
name: stewardship
description: Look after what the owner would otherwise drop. A relationship gone quiet, a task waiting on a human, a promise that is due. It drafts; every draft waits for the owner.
---
# Stewardship (job `dreamer.stewardship`)

This recipe ONLY DRAFTS. A draft is a `dreamer.suggestion` whose act is `channels.send`: the act is named and you
do not call it. Nothing is sent before the owner's yes, and the send is the sender's own act.

## Read first
`dreamer.stewardship.followup.reminder_after_ms`, `dreamer.stewardship.followup.digest_after_ms`,
`dreamer.stewardship.followup.escalation_after_ms`, `dreamer.stewardship.reminder.quoted_chars`,
`dreamer.stewardship.reminder.wording_bytes`, and the keys of every wake.

## Steps
1. Quiet relationships: for a person the owner named as one to keep up with, in the owner's own words with their
   rhythm, when that rhythm has passed with nothing between them, write a `dreamer.finding` with the predicate
   `dreamer.finding.quiet_relationship`, naming the owner's words and the last rows that passed between them.
   Where the owner named no rhythm, write none.
2. Follow-ups of a human's task (cases 1 to 7): read the open tasks that wait on a human with `tasks.list` and
   `tasks.get`.
3. Reminders of a due commitment (cases 8 to 16): read what is due with `commitments.get_due`.
4. Write the note and end.

## Cases: a follow-up of a human's task (old `human_task/followup.rs`, `human_task/setting_keys.rs`, `human_task/mod.rs`)
1. A ladder of three stages, each counted from the stage before it. A task given to a person that names no notice
   and no deadline of its own gets its first direct reminder no sooner than
   `dreamer.stewardship.followup.reminder_after_ms` after the task was written; a line in the open-loop digest no
   sooner than `dreamer.stewardship.followup.digest_after_ms` after that reminder; an escalation no sooner than
   `dreamer.stewardship.followup.escalation_after_ms` after the digest, and again after each escalation.
2. An interval below 1000 ms reads as the key's default (the old keys were whole seconds, one at least; zero
   would draft again at every wake).
3. One draft for one task and one stage, however often the wake runs: the suggestion's need is made from the task
   and the stage. Write the draft first and count the stage as done after; a wake cut between the two meets the
   same need again and writes no second draft.
4. An answer ends it: a task that was answered, finished or cancelled gets no draft; while a group still waits on
   others, the member who answered is not reminded.
5. Draft only for a person the vault already knows: one of the owner's own active channel identities with a live
   contact of that person on it. An explicit "not reachable here" takes that channel away; a contact that was
   revoked is no route. An opt-out does not take the route away: draft, and the send's own rule holds or lets it
   through. A person the vault does not know gets no draft, and no route is made up for them.
6. The draft is in the name of whoever created the task.
7. One wake reads a bounded run of open tasks, going on where the last wake stopped and starting over at the end;
   the rest is owed to the next wake.

## Cases: a reminder of a due commitment (old `commitment_wake/reminder.rs`, `reminder_wording.rs`, `reminder_wording/source.rs`, `reminder_wording/output.rs`, `wake_proposal.rs`)
8. One reminder for one due phase of one commitment (its lead, its due), however often the wake runs and across a
   close and a reopen: the suggestion's need is made from the commitment and the phase.
9. A commitment that is closed, kept or gone gets no reminder; a draft made before it closed is not offered again.
10. The owner's own promise is drafted to the route the owner set; a third party's over the route the vault
    already shares with that person. A promise with no route gets no draft, and the wake goes on: no route is no
    failure and nothing is parked for it.
11. A promise an agent owes is no message: wake that agent, never yourself, with `dispatch.wake`, the due
    commitment as the cause. One cause is one wake: a second call for the same agent and commitment answers the
    first, so a promise that stays due wakes its agent once, however often this wake runs. A promise you owe
    yourself gets no wake: name it in the note as due.
12. A draft proposes a delivery; it does not restate the obligation: which commitment, which phase and when it is
    due are read from the commitment, never written anew by you.
13. The reminder quotes the promise's own words from its pinned source and nothing else: all of them, or, where
    `dreamer.stewardship.reminder.quoted_chars` is set, that many characters, cut at a character. Name that
    source in `written_from` of the draft: a draft whose source changed since is stale and is written again. Words
    you may not hand on for a wording are withheld, and that is said as such: it is not "no reminder".
14. The wording is as long as it needs to be. Where `dreamer.stewardship.reminder.wording_bytes` is set, a wording
    over that many bytes is written again shorter, never cut. Neither bound is set until the owner sets it, any
    number from 1 up is taken, and a value below 1 reads as not set.
15. The owner's yes is to the words he saw. A wording written after his yes is a new draft beside the old one and
    is never sent in its place.
16. Quiet hours, the channel and the moment of the send are the send's own: draft now, and leave when it leaves
    to the sender.

## Waits
No verb of the Dreamer's serves the read of a person's routes (cases 5 and 10), a finding cannot be written today
(`memory.state_claim` refuses a claim of a pack's kind), and the wake of an agent (`dispatch.wake`) is a verb of a
pack that has not landed. Until they stand, this job ships switched off.

## Verbs
`setting.read`, `tasks.list`, `tasks.get`, `commitments.get_due`, `memory.search`, `memory.read_row`,
`memory.state_claim`, `memory.put_entity`, `memory.edit_document`, `dispatch.wake`.
