# pack-meetings: notes of the first build

- Lines of Rust: 1,658 of code (tests apart), 674 of tests (pure, and through the base host with a test pack
  in the place of `calendar`). The built pieces stand for 3,406 old lines (table below); the follow-up's 1,113 are not
  built.
- Seconds on the builders' machine (`tools/crate_seconds.sh`, the median of three checks, with other builders on the
  machine): `cargo check -p pack-meetings` after a one-line edit 0.75 s; `cargo test -p pack-meetings` with its build
  7.9 s; the 20 tests themselves run in about 1 s.
- Files opened outside the crate: about 60 (counted in the builder's hand-in).

`calendar` has not landed. EVERY test through the base host runs against `tests/meetings/calendar_stand_in.rs`, a test
pack that writes and answers the PUBLISHED forms of `calendar` (its names at commit 6d3defae: the entity
`calendar.event` with its fields, the claims `calendar.time_kind`, `calendar.attendee`, `calendar.status` with their
value forms, `calendar.read` -> `EventSeen` field for field, `calendar.occurrences` in the zone `UTC`). Its put and
cancel are the example's own short ways. The forms this pack decodes are copied in `src/calendar_forms.rs`; the test
with `calendar` as a dev-dependency, comparing one request and one answer byte for byte, is owed after its landing.

## The gate (the brief, section 6)

| # | sentence | result | test (or what is proved) |
|---|---|---|---|
| 1 | an event with an attendee is a meeting and says why; one with only the owner is none, nothing armed or written | PASSED, against the test pack for `calendar`; MEET-N2 for a reader not shown every claim | `an_event_with_an_attendee_outside_the_vault_is_a_meeting_and_one_with_only_the_owner_is_none` |
| 2 | the brief is delivered once at the start less the lead, promises first, at most the words, no row before; blank with nothing to say | PASSED, against the test pack (promises first is proved on the pure part: `the_brief_holds_at_most_the_ceiling_promises_first`, `a_row_that_only_partly_fits_is_cut_to_the_words_that_remain`; the test pack has no promise kind) | `at_the_start_less_the_lead_the_brief_is_delivered_once_and_blank_with_nothing_to_say` |
| 3 | move the event: the old time delivers nothing, the new time once | PASSED, against the test pack | `move_the_event_after_the_brief_was_armed_and_the_old_time_delivers_nothing_and_the_new_time_delivers_once` |
| 4 | a landed session writes `held` with the session as its source, once; no question | NOT PASSED: NAMES[source-import], MEET-N1 | the evidence path is proved by a person's call (`meetings.outcome.record`, sentence 6); a claim the entry that hears states lands proposed (MEET-N1, `a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked`) |
| 5 | asked after the grace, once more the next morning, then `unknown` with no ask open; exactly twice across a close, a reopen and a tick | NOT PASSED: G9 (no typed question reaches the owner) | `with_no_evidence_the_question_is_asked_after_the_grace_once_more_the_next_morning_and_then_rests` proves the job fires after the grace, not before the morning's hour, once more at it, then rests settled, exactly twice across a reopen; the head stays `unknown` |
| 6 | the owner answers `no_show` a day later over a machine's `held`: the owner's is the head, the machine's still read | PASSED, against the test pack | `the_owner_answers_no_show_a_day_later_over_a_machines_held_and_the_machines_claim_is_still_read` |
| 7 | a reader who may not see a note gets a brief without it; a member with no power reads no outcome, brief or draft | NOT PASSED: NAMES[recall-ranking] (the brief reads no note in this build) | `a_member_with_no_power_at_the_events_place_reads_no_outcome_brief_or_draft` proves the second half (no draft exists in this build) |
| 8 | erase the event: outcome and opt-in go; erase a turn a draft rests on: the draft and a brief citing it go | NOT PASSED: NAMES[source-import] (no draft, no turn) | `erase_the_event_and_its_outcome_and_opt_in_go_in_the_erases_commit` proves the first half by a scan of every stored row |
| 9 | the losses: the draft held on `model-routing`'s line; the approve held as an outbound send, exactly one message | NOT PASSED: MW-1, NAMES[source-import] (the follow-up is not built) | nothing of the four losses is reached by this build: no verb sends, pays or holds a secret |

A call by hand of either job writes nothing (`a_call_by_hand_of_the_jobs_counts_no_ask_and_delivers_no_brief`): an
armed job's verb cannot be core-only (MEET-N3), and only the pack's own firing counts an ask.

The four every pack owes: installed and used with no step by hand (every test: `install` and ticks); a close, a reopen
and a tick give the same result once (sentence 5's test); a second reader who must not see does not see (sentence 7's
test, in the same place without the power); an erase reaches everything with the pack's body switched off (sentence 8's test, a scan of every stored row for
the event's stored id, then switched on again with no refusal). NOT done: the second reader in another place with the
power.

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
the max by (owner's answer, recorded moment, claim id), the same on every machine; the question is due only for a
meeting, not cancelled, with no outcome claim; the brief's ranking (section, newest first, id), the ceiling spent
top-down with a partial cut, blank when nothing survives; the brief's moment is none before the epoch; the re-ask on
the next local day at the hour, the offset read at both ends (`plan_check_in_re_ask`, line for line); an all-day,
floating, cancelled or backward event is no meeting; `external_only` off gives every such event a brief, as the old
policy had it.

Rules NOT kept, each with its reason:
- A withheld claim about the event made the old test answer "no meeting" (`readable_event_in_txn`): the view counts no
  withheld claim (MEET-N2).
- The old outcome superseded the earlier head in place; here a pack states claims beside each other (no supersede from a
  pack's seat), so a machine claim the old code had closed by a newer machine claim is still believed, and shows as
  disputing an owner's answer when it disagrees.
- The re-ask's own lateness is not checked against the catch-up window (only the first ask's is); the offset is read
  once, at the event's start, from `calendar.occurrences` (the old read it at the ask and at the morning).
- A recurring event: only its first occurrence (`EventSeen::span_utc`) is watched.
- A tie to a promise: the old test read claims `commitment.*` on the event. The landed `commitments` pack keeps a
  promise as a record and states no claim about an event, and has no read of the promises tied to one; the prefix
  `commitments.` is kept and reads nothing from it today, so neither the test's commitment reason nor the brief's
  promises come from that pack yet (a line for the lead: a read of `commitments` by event).

## What stays after an erase, and why
The erase of `calendar`'s event takes the two claims (their key begins with the event) and the watch row (declared
`goes_with(calendar.event)`, keyed `<event stored id>/watch`). A brief's record names the event's row and the claims it
cites as its sources and goes with any of them. The watch row holds ids, times and counts: no word. Nothing of this
pack stays.

## Not done, each with its reason
- The follow-up (draft, discard, approve; the kind `meetings.follow_up`; `meetings.drafted`; the two byte keys): NOT
  STARTED. The draft reads the landed session's turns through `source-import`'s read verb, whose brief names it
  (`import.read`) without a form: there is nothing to decode (NAMES[source-import]). Its model call through
  `model-routing` is held on a payer's line only for a paid offer, which that pack refuses today (MW-1). The approve
  needs a draft. Not declared: a verb no code ends in is not declared.
- `meetings.brief.withdraw`: takes back a notice (G84), which does not exist; not declared, and the deliver's undo is
  `Unstated`.
- The typed question (G9) and the notice of a brief (G84): the jobs count and end in their receipt words.
- The brief reads no note, thread or change of the attendees: `recall-ranking`'s recall verb has no names.
- `meetings.outcome.rested_keep_secs`: no code reads it without G9.

## The names other packs lean on
`crm` reads `meetings.outcome`: a claim on the event, value `<outcome>;<basis>;<recorded at, UNIX seconds>`; the head
rule above; or the read `meetings.outcome.read`. The whole list is in `NAMES.md` of the builder's hand-in; the
constants are in `src/lib.rs`, the forms in `src/forms.rs`.

## Choices marked in the code
`CHOICE[MEET-2]` the outcome is `meetings.outcome`. `CHOICE[G81]` the arming of the guide replaces the host's pass.
MEET-1 (the landing is `source-import`'s) and MEET-5 (the recipe's rule) belong to the follow-up, not built.
