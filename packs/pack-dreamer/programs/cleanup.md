---
name: cleanup
description: A program, no model. Find rows that carry nothing and items that aged out by a closed-form test, archive them with a way back, and report.
---
# The cleanup (job `dreamer.cleanup`)

A PROGRAM: every step is a test with one answer. Ask no model. It ARCHIVES and does nothing stronger: an archive
hides a row, keeps it whole and comes back by `memory.restore`.

## Read first
`dreamer.cleanup.mode`, `dreamer.cleanup.age`.

## Steps
1. Scan the candidates (cases 1 to 8) with `memory.read_by_kind` and `tasks.list`, each list to its end.
2. Read each candidate again right before its archive; one that no longer passes its test is left alone.
3. At `dreamer.cleanup.act_and_report`: archive each with `memory.archive`, then write ONE note for the whole run
   with the key of every archived row in its field `archived`. At `dreamer.cleanup.list_first`: archive nothing;
   write the note with the list, for the owner first. Any other value reads as `dreamer.cleanup.list_first`.
4. End.

## Cases (old `vault_cleanup/mod.rs`, `tripwire.rs`, `person_provenance.rs`, `scan.rs`, `retention.rs`)
1. The test is closed-form: it answers from the row's kind, whether it is live, the owner's kept mark, the claims
   about it and its edges, and nothing else. No score, no threshold, no ranking, no "probably".
2. An empty person: a person the extraction minted, with zero live claims about it. It needs BOTH the positive
   evidence that the extraction minted it AND no live claim. One live claim of any source keeps it.
3. A person written any other way, a replaced revision, and a person whose minting evidence is missing or does not
   read are no candidates: no claims is not evidence of who made the row.
4. A person an attempt minted is spared while a try of that attempt is still pending: its claims land in a later
   write.
5. An empty summary: zero live claims about it and no member edge and no reference edge, in either direction.
   The list of edges that keep a summary is wide on purpose: an edge can only keep a row.
6. A row the owner kept at this revision, an archived row and a deleted row are no candidates.
7. An aged task: a finished task older than the days `dreamer.cleanup.age` gives for `task`. A value of 0 switches
   this off. A task's bytes are kept.
8. An aged note is not this program's: the notes pack ages its own notes by their kind's days, and keeps a durable
   note, a sealed one and a kind that names no days.
9. One note for one run, never one for each row; the owner can bring back the whole run from it.
10. That a new mention brings an archived person back is the write of Memory, not a step of this program.

## Waits
No verb serves three things the test of an empty person reads: the evidence that the extraction minted the person,
whether a try of that attempt is pending, and the owner's kept mark (cases 2 to 4 and 6). Until one does, this job
ships switched off.

## Verbs
`setting.read`, `memory.read_by_kind`, `memory.read_row`, `tasks.list`, `memory.archive`, `memory.put_entity`,
`memory.edit_document`.
