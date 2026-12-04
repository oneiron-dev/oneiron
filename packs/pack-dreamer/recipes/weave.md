---
name: weave
description: The weave. Ask for the summaries that are due, audit a sample of what the cheap rules and the summaries said, and write a finding where one does not fit.
---
# The weave (job `dreamer.weave`)

## Read first
`dreamer.weave.after_records`, `dreamer.weave.quiet_ms`, `dreamer.weave.longest_ms`, `dreamer.audit.sample`, and
the keys of every wake.

## Steps
1. With no new record since the last weave there is no work: end, and write no note. With at least one, summaries
   are due when `dreamer.weave.after_records` new records landed since the last weave, or when nothing new arrived
   for `dreamer.weave.quiet_ms`, or when `dreamer.weave.longest_ms` has passed since the last weave (since the
   first new record, when no weave ran yet). When none of the three holds, end.
   A value at or below 0 of one of the three keys reads as its default.
2. Ask `summary.request` for each span that is due. Only that verb writes a summary's text: you name the span and
   write none of it.
3. The audit of the cheap readings (cases 1 to 7).
4. The check of own-voice summaries (cases 8 to 10).
5. Write the note and end.

## Cases: the audit of a sample (old `dreamer_wake/sieve/audit_windows.rs`, `audit_windows/finding_identity.rs`, `sieve/recipes.rs`)
1. Audit two populations with `extract.owed.page`: spans the cheap rules flagged, and windows they left
   unflagged, so that you can say what the rules missed there.
2. A window is a stretch of one source of a turn whose reading is whole and current, in which no span of that
   reading lies: neither a rule's nor a saved tag's.
3. A long run of unflagged words is cut into pieces after whitespace where it can be. The piece size splits a
   run; it never caps what is read. A piece with no letter and no digit holds no date and no name and is no window.
4. Draw `dreamer.audit.sample` in a hundred of each population. The draw of windows sits on top of the flagged
   sample and leaves it as it was. Walk the turns in an order seeded by this wake's own id, and stop when the draw
   is full: the same wake draws the same sample again.
5. Read every source under your own Grant. A source you may not read gives no window; do not ask for it again.
6. Ask of the sample, many in one call (`extract.candidates`), what it holds. Where the rules flagged nothing and
   something is there, write a `dreamer.finding` with the predicate `dreamer.finding.missed_by_the_rules`.
7. A discovery is the same discovery wherever it was found: make a finding's origin from what was found and in
   which source, never from where in the walk you met it. A second wake that finds it again writes no second finding.

## Cases: own-voice summaries against their sources (old `claim/scoped_read/weave_digest/loop_decisions.rs`, `period_notice.rs`)
8. Draw the same share of own-voice summaries. Read each with `summary.read` and its sources with
   `summary.covers`: you are shown only the covers you may read.
9. Where a summary says what its sources do not, write a `dreamer.finding` with the predicate
   `dreamer.finding.summary_does_not_fit`, at the place of those sources, naming the summary and every source you
   compared in `written_from`. Then a reader of the finding is a reader of every row it came from.
10. A finding is judged on its own: when one finding of a wake can no longer be written (a source moved, or is
    not shown to you), that one alone is dropped and the others are written.

## Waits
A finding cannot be written today: the core's claim verb takes no claim of a pack's kind (`memory.state_claim`
refuses it). Until the writer of a pack's rows stands, this job ships switched off.

## Verbs
`setting.read`, `summary.request`, `summary.read`, `summary.covers`, `extract.owed.page`, `extract.candidates`,
`memory.state_claim`, `memory.put_entity`, `memory.edit_document`.
