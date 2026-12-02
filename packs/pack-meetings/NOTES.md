# pack-meetings: notes of the build (the first mend run after the second reading)

- Lines of Rust: 1,706 of code (tests apart), 910 of tests (pure, and through the base host with a test pack
  in the place of `calendar`). The mend run added 48 lines of code and 236 of tests. The built pieces stand for 3,406
  old lines (table below); the follow-up's 1,113 are not built.
- Seconds on the builders' machine (`tools/crate_seconds.sh pack-meetings`, the median of three, with other builders on
  the machine): `cargo check -p pack-meetings` after a one-line edit 0.31 s (0.43 s for the workspace's check); its
  tests with their build 2.0 s; the 26 tests run in about 1.5 s.
- Files opened outside the crate: counted in the builder's hand-in.

`calendar` has not landed. EVERY test through the base host runs against `tests/meetings/calendar_stand_in.rs`, a test
pack that writes and answers the PUBLISHED forms of `calendar` (the entity `calendar.event` with its fields, the claims
`calendar.time_kind`, `calendar.attendee`, `calendar.status` with their value forms, `calendar.read` -> `EventSeen` field
for field, `calendar.occurrences` in the zone `UTC`, `calendar.event.put` and `calendar.event.cancel` in their own
forms, absolute time alone). The forms this pack decodes are copied in `src/calendar_forms.rs`; the test with
`calendar` as a dev-dependency, comparing one request and one answer byte for byte, is owed after its landing.

## What the pack reads of other packs
- The event's facts are what `calendar.read` ANSWERS (time kind, attendees, status), at the heard row's place in the
  entry that hears and at the watch row's place in a job (page 15, C-9 landed). The body reads no claim of another pack
  for them; of Memory's claims it reads its own kinds only (`meetings.outcome`, `meetings.opt_in`).
- The one row of another pack it reads by key is the evidence a caller cites: a `calendar.status` claim (calendar's
  names publish its claims as rows to read), checked to be about the event, believed, `cancelled` on an explicit
  basis, said before the start.
- `commitments`: its names tie a promise to a task, never to an event; nothing is read. `crm`: not built
  (`NAMES[crm]`), nothing read.

## The gate (the brief, section 6)

Every PASSED is "against a test pack in the place of calendar".

| # | sentence | result | test (or what is proved) |
|---|---|---|---|
| 1 | an event with an attendee is a meeting and says why; one with only the owner is none, nothing armed or written | NOT PASSED: MEET-N4 (calendar names no fact that an attendee is the vault's own); MEET-N2 | `an_event_none_of_whose_attendees_is_shown_outside_the_vault_is_no_meeting_and_arms_nothing_until_the_owner_opts_it_in`: the owner alone, people of the vault and an outside address are no meeting, no watch, no job fired, no row; the opt-in arms in its own commit and says why |
| 2 | the brief is delivered once at the start less the lead, promises first, at most the words, no row before; blank with nothing to say | NOT PASSED: G84 ("delivered" is a record `meetings.brief` a person reads; no notice reaches a person) | `at_the_start_less_the_lead_the_brief_is_delivered_once_and_blank_with_nothing_to_say`: the record once at the moment, none a second before, none for a blank brief; the cap on the whole text and promises first on the pure part (`the_brief_holds_at_most_the_ceiling_promises_first`); no promise is read (no name of `commitments` ties one to an event) |
| 3 | move the event: the old time delivers nothing, the new time once | PASSED, against a test pack in the place of calendar (on the brief's record; a notice to a person is G84, as in 2) | `move_the_event_after_the_brief_was_armed_and_the_old_time_delivers_nothing_and_the_new_time_delivers_once`: `calendar.event.put` of the same UID in its own form, no tick between the move and the old moment, the new start less the lead asserted, once at it |
| 4 | a landed session writes `held` with the session as its source, once; no question | NOT PASSED: NAMES[source-import], MEET-N1 | `meetings.outcome.record` refuses held and no show (`meetings.evidence_not_landed`); the hearing's `cancelled_pre_start` lands proposed (MEET-N1) and is not the head (`a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked`) |
| 5 | asked after the grace, once more the next morning, then `unknown` with no ask open; exactly twice across a close, a reopen and a tick | NOT PASSED: G9 (no typed question reaches the owner) | `with_no_evidence_the_question_is_asked_after_the_grace_once_more_the_next_morning_and_then_rests`: the job fires after the grace, not before the morning's hour, once more at it, then rests settled, exactly twice across a reopen; the head stays `unknown` |
| 6 | the owner answers `no_show` a day later over a machine's `held`: the owner's is the head, the machine's still read | NOT PASSED: NAMES[source-import], MEET-N1 (no machine writes a believed `held`) | `the_owners_newest_answer_is_his_answer_and_his_unknown_after_his_no_show_clears_it`; `an_outcome_that_lands_proposed_settles_nothing_and_says_proposed` (an agent's cancel beside the Owner's `unknown`: proposed, the head stays his) |
| 7 | a reader who may not see a note gets a brief without it; a member with no power reads no outcome, brief or draft | NOT PASSED: NAMES[recall-ranking] (the brief reads no note in this build) | `a_member_with_no_power_at_the_events_place_reads_no_outcome_brief_or_draft` proves the second half (no draft exists in this build) |
| 8 | erase the event: outcome and opt-in go; erase a turn a draft rests on: the draft and a brief citing it go | NOT PASSED: NAMES[source-import] (no draft, no turn) | `erase_the_event_and_its_outcome_and_opt_in_go_in_the_erases_commit` proves the first half by a scan of every stored row |
| 9 | the losses: the draft held on `model-routing`'s line; the approve held as an outbound send, exactly one message | NOT PASSED: MW-1, NAMES[source-import] (the follow-up is not built) | nothing of the four losses is reached by this build: no verb sends, pays or holds a secret |

Other doors proved: a job's verb called by hand is refused first, `meetings.job_only`, alike for a watched key and for
none (`a_call_by_hand_of_the_jobs_is_refused_alike_for_a_watched_key_and_for_none`); each firing reads the event again
and runs one shared test (`a_firing_at_its_old_moment_after_a_move_or_a_cancel_writes_nothing_and_counts_no_ask`,
checked to fail with that test switched off); a machine's outcome is earned only by a row that is evidence of it about
this event (`a_machines_outcome_is_earned_only_by_a_row_that_is_evidence_of_it_about_this_event`); one outcome claim for
one event and one evidence row (Memory refuses a second of that origin, `memory.row_exists`).

The four every pack owes: installed and used with no step by hand (every test: `install`, the Owner's calls, ticks; the
one Grant a test gives is the Owner's own `grant.give` of the role `delegate` to an agent); a close, a reopen and a tick
give the same result once (sentence 5's test); a second reader who must not see does not see (sentence 7's test); an
erase reaches everything with the pack's body switched off (sentence 8's test).

## The old lines

| piece | mark | old file(s), lines | new file(s), lines |
|---|---|---|---|
| the test | PORT | `calendar/meeting/mod.rs` 275, `calendar/meeting/facts.rs` 108 | `meeting_test.rs` 73, `body/reads.rs` (part) |
| the outcome's ladder | PORT | `calendar/outcome.rs` 736, `calendar/outcome/conditional.rs` 249, `calendar/outcome/dispute.rs` 105 | `ladder.rs` 96, `body/writes.rs` 137 |
| the brief's order and the due times | PORT | `calendar/prep/pack.rs` 541, `prep/wake.rs` 162, `prep/lens.rs` 99, `prep/mod.rs` 72 | `brief.rs` 98, `body/reads.rs` 82 |
| the declaration, keys, claim names | REWRITE | `calendar/prep/setting_keys.rs` 209, the wire forms (76 + 67 + 84), the records (57), `gate/policy_manifest_doors/calendar_outcome_grace.rs` 162 | `lib.rs` 164, `declaration.rs` 131, `forms.rs` 324 |
| the two one-time jobs and their arming | REWRITE | `calendar/prep/home_node.rs` 321, `oneiron-server/src/calendar_host/card_pass.rs` 83 | `body/jobs.rs` 238, `body/mod.rs` 181 |
| the card table with its re-ask state | DROP | `calendar/inbox_card.rs` 785 | its invariant: the watch row's `asks` and `settled` (sentence 5's test) |
| the approval and scheduled send of a follow-up | DROP | `calendar/follow_up.rs` 776 | not built (the follow-up waits) |
| the follow-up draft's rule | PORT | `follow_up/producer.rs` 266, `producer/source.rs` 730, `producer/reply.rs` 117 | NOT STARTED |
| `calendar`'s forms this pack reads | copy of published names | none | `calendar_forms.rs` 128 |

Rules each port kept (each a property or a case in `src/tests.rs`): silence is `unknown`; elapsed time earns nothing;
a cancel earns `cancelled_pre_start` only before the start; the owner's answer other than `unknown` is the head over
every machine claim; an owner's `unknown` (a reschedule) answers nothing and later evidence settles it; the head is
the max by (owner's answer, recorded moment, claim id), the same on every machine; the owner's newest answer withdraws
his earlier ones (property test); the question is due only for a
meeting, not cancelled, with no outcome claim; the brief's ranking (section, newest first, id), the ceiling spent
top-down with a partial cut, blank when nothing survives; the brief's moment is none before the epoch; the re-ask on
the next local day at the hour, the offset read at both ends (`plan_check_in_re_ask`, line for line); an all-day,
floating, cancelled or backward event is no meeting; `external_only` off gives every such event a brief, as the old
policy had it.

Rules NOT kept, each with its reason:
- An attendee outside the vault no longer makes a meeting by itself: `calendar.read` names no fact that an attendee is
  the vault's own (MEET-N4), so the test fails closed and only the opt-in makes a meeting.
- The old outcome superseded the earlier head in place; here a pack states claims beside each other, so a machine claim
  the old code had closed by a newer machine claim is still believed, and shows as disputing an owner's answer when it
  disagrees (the owner's own earlier answers are withdrawn).
- A withheld claim about the event made the old test answer "no meeting" (`readable_event_in_txn`): the view counts no
  withheld claim (MEET-N2).
- The re-ask's own lateness is not checked against the catch-up window (only the first ask's is); the offset is read
  once, at the event's start, from `calendar.occurrences` (the old read it at the ask and at the morning; the Owner's
  own zone is calendar's civil time, BOOK-N1).
- A tie to a promise or a campaign makes no meeting: no name of `commitments` ties a promise to an event; `crm` is not
  built.

## What stays after an erase, and why
The erase of `calendar`'s event takes the two claims (their key begins with the event) and the watch row (declared
`goes_with(calendar.event)`, keyed `<event stored id>/watch`; once erased that key stays shut, and a new event has a new
id). A brief's record names the event's row as its source and goes with it. The watch row holds ids, times and counts:
no word. Nothing of this pack stays.

## Not done, each with its reason
- The follow-up (draft, discard, approve; the kind `meetings.follow_up`; `meetings.drafted`): NOT STARTED
  (NAMES[source-import], MW-1).
- `meetings.brief.withdraw`: takes back a notice (G84), which does not exist; not declared.
- The typed question (G9) and the notice of a brief (G84): the jobs count and end in their receipt words.
- The brief holds the attendees as said (from `calendar.read`); the old held only the decoded words of an open promise
  the reader is involved in, and threads from recall (`NAMES[recall-ranking]`; no read of `commitments` ties one to
  an event). OPEN.
- A heard change whose `calendar.read` is refused or held is passed over: nothing is armed for it until the event's next
  change (no retry is built). OPEN.
- A watch for every occurrence of a series: today the first (`EventSeen::span_utc`); cost: a read of
  `calendar.occurrences` by page and a watch row per occurrence. OPEN.
- The Owner's zone at the re-ask hour (BOOK-N1: civil time is calendar's). OPEN.
- A watch made on a paired machine that is not the home: its jobs are armed there and do not fire (PACK.md says so).
- The watch row declares no reader rule (read by this pack's body alone); a job's verb called by hand is refused before
  any lookup, so no caller learns of it.

## The names other packs lean on
`crm` reads `meetings.outcome`: a claim on the event, value `<outcome>;<basis>;<recorded at, UNIX seconds>`; the head
rule above; or the read `meetings.outcome.read`. The whole list is in `NAMES.md` of the builder's hand-in; the
constants are in `src/lib.rs`, the forms in `src/forms.rs`.

## Choices marked in the code
`CHOICE[MEET-2]` the outcome is `meetings.outcome`. `CHOICE[G81]` the arming of the guide replaces the host's pass.
MEET-1 (the landing is `source-import`'s) and MEET-5 (the recipe's rule) belong to the follow-up, not built.
