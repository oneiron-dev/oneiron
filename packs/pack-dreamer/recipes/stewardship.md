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
2. Follow-ups of a human's task (cases 1 to 6): read the open tasks that wait on a human with `tasks.list` and
   `tasks.get`.
3. Reminders of a due commitment (cases 7 to 14): read what is due with `commitments.get_due`.
4. Write the note and end.

## Cases: a follow-up of a human's task (old `human_task/followup.rs`, `human_task/setting_keys.rs`, `human_task/mod.rs`)
1. Three stages by the age of the open ask: a reminder after
   `dreamer.stewardship.followup.reminder_after_ms`, a line in the owner's digest after
   `dreamer.stewardship.followup.digest_after_ms`, an escalation to the owner after
   `dreamer.stewardship.followup.escalation_after_ms`.
2. One draft for one task and one stage, however often the wake runs: the suggestion's need is made from the task
   and the stage, and a stage that has its draft gets no second one.
3. An answer ends it: a task that was answered, finished or cancelled gets no draft, and an open draft for it is
   left for the owner to dismiss; while a group still waits on others, the member who answered is not reminded.
4. Draft only where a route to that human is live: a contact that was revoked is no route, and a standing "do not
   contact" on the person wins over a live route.
5. One wake reads a bounded page of open tasks, oldest follow-up first; the rest is owed to the next wake.
6. A draft names the task and the ask it follows up, and quotes no more of them than the owner wrote.

## Cases: a reminder of a due commitment (old `commitment_wake/reminder.rs`, `reminder_wording.rs`, `reminder_wording/source.rs`, `reminder_wording/output.rs`, `wake_proposal.rs`)
7. One reminder for one due phase of one commitment (its lead, its due), however often the wake runs and across a
   close and a reopen: the suggestion's need is made from the commitment and the phase.
8. A commitment that is closed, kept or gone gets no reminder; a draft made before it closed is not offered again.
9. The owner's own promise is drafted to the route the owner set; a third party's over the route the vault
   already shares with that person. A promise with no route gets no draft.
10. A promise an agent owes is no message: wake that agent with `dispatch.wake`, the due commitment as the cause.
11. The reminder quotes the promise's own words from its pinned source and nothing else: at most
    `dreamer.stewardship.reminder.quoted_chars` characters, cut at a character and never inside one.
12. The whole wording is at most `dreamer.stewardship.reminder.wording_bytes` bytes. A wording over it is written
    again shorter, never cut.
13. The owner's yes is to the words he saw. A wording written after his yes is a new draft beside the old one and
    is never sent in its place.
14. Quiet hours, the channel and the moment of the send are the send's own: draft now, and leave when it leaves
    to the sender.

## Verbs
`setting.read`, `tasks.list`, `tasks.get`, `commitments.get_due`, `memory.search`, `memory.read_row`,
`memory.state_claim`, `memory.put_entity`, `memory.edit_document`, `dispatch.wake`.
