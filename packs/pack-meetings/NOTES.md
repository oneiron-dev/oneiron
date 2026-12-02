# pack-meetings: notes of the build (the eighth run, a follow-up of the landed pack)

- Lines of Rust: 1,976 of code (tests apart), 1,672 of tests (pure, and through the base host with a test pack
  in the place of `calendar`). The eighth run added 6 lines of code and took out 4 (net 2), and 757 of tests less 692
  (net 65: the split of `tests/meetings/main.rs` into six modules, a test of the watch's place, the lineage and the
  every-table scan). The built pieces stand for 3,406 old lines (table below); the follow-up's 1,113 are not built.
- Seconds on the builders' machine (`tools/crate_seconds.sh pack-meetings`, the machine shared): `cargo check -p
  pack-meetings` after a one-line edit 0.55 s (0.88 s for the workspace's check); its tests with their build 6.81 s;
  the 48 tests (17 pure, 31 through the base host, one binary) run in about 2.3 s.
- Files opened outside the crate: counted in the builder's hand-in.

`calendar` has not landed. EVERY test through the base host runs against `tests/meetings/calendar_stand_in.rs`, a test
pack that writes and answers the PUBLISHED forms of `calendar` (the entity `calendar.event` with its fields, the claims
`calendar.time_kind`, `calendar.attendee`, `calendar.status` with their value forms, `calendar.read` -> `EventSeen` field
for field, `calendar.occurrences` in the zone `UTC`, `calendar.event.put` and `calendar.event.cancel` in their own
forms, absolute time alone). The test pack answers from ITS OWN copies of calendar's `EventSeen` and `AttendeeSaid`
(three fields an attendee, as calendar's branch writes them), so the pack's copy in `src/calendar_forms.rs` is read
against them: `calendars_published_answer_with_attendees_reads_field_for_field_in_the_packs_form` (red while the pack's
copy had a fourth field). The test with `calendar` as a dev-dependency is owed after its landing.

## What the pack reads of other packs
- Calendar's forms as published at calendar's tip e8630d1e (`shared/names/calendar.md`): an attendee's claim value is
  the COUNTED form `<n>:<role><m>:<partstat><address as said>` (`AttendeeSaid::claim_value`; the brief cites each line
  against it: `the_brief_cites_each_attendees_claim_in_calendars_counted_form`, blank before the mend); `EventSeen` ends
  with `attendee_outside: Vec<bool>` and `status_said_at: Option<u64>`, nothing added inside `AttendeeSaid`; "external
  only" and the attendee reason read `attendee_outside`. The stand-in of calendar answers in exactly these forms and
  marks an attendee outside by calendar's rule as far as it knows it (an Owner's hex id is the vault's own; it holds no
  attached account's own address, so every other attendee is outside). Every sentence is proved against that
  stand-in; the door against the real pack calendar is owed to the run after calendar lands.
- An import from a calendar account (CAL-N1 with MEET-N1, landing 58): the stand-in of calendar states an imported
  cancel `Source::Imported` with the account as its only source, as calendar's sync does. When the Owner HIMSELF has
  admitted the account (`setting.set_at_row`, `calendar.import.settles`, the account's row) it lands settled and the
  hearing keeps the machine's cancel (`a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head`).
  From an account NOBODY admitted the cancel lands proposed: the meeting's fact stays proposed, the pack states no
  outcome from it and the Owner is asked (`a_cancel_imported_from_an_account_nobody_admitted_stays_proposed_and_the_owner_is_asked`).
  The admission is set on the machine that imports (it does not travel yet, page 22). The pack's OWN outcome claim from
  the hearing still lands proposed (MEET-N1, its outside writer): the admission settles calendar's facts, not the pack's.
- The event's facts are what `calendar.read` ANSWERS (time kind, attendees, status), at the heard row's place in the
  entry that hears and at the watch row's place in a job (page 15, C-9 landed). The body reads no claim of another pack
  for them; of Memory's claims it reads its own kinds (`meetings.outcome`, `meetings.opt_in`) and, for the KEYS a brief
  cites, the believed `calendar.attendee` claims under the event's own key prefix that the act's view shows, matched to
  each attendee `calendar.read` names by the published value `<role>;<partstat>;<address as said>` (calendar's names:
  one claim for each attendee). A claim the reader is not shown gives no line.
- The one row of another pack it reads by key is the evidence a caller cites: a `calendar.status` claim (calendar's
  names publish its claims as rows to read), checked to be about the event, believed, `cancelled` on an explicit
  basis, said before the start: when it is cited and again at EVERY read of the machine outcome that cites it.
- `commitments`: its names tie a promise to a task, never to an event; nothing is read. `crm`: not built
  (`NAMES[crm]`), nothing read.

## The gate (the brief, section 6)

Every PASSED or "in part" is "against a test pack in the place of calendar". Each line says exactly as far as its test
proves, and no further.

| # | sentence | result | test (and what it proves) |
|---|---|---|---|
| 1 | an event with an attendee is a meeting and says why; one with only the owner is none, nothing armed or written | NOT PASSED: MEET-N2 (MEET-N4 is answered by calendar's `attendee_outside`, proved against the stand-in of calendar only) | `an_event_with_an_attendee_outside_the_vault_is_a_meeting_and_the_owner_alone_is_none_until_he_opts_it_in`: against the stand-in answering `attendee_outside` by calendar's published rule, the Owner alone is no meeting with nothing armed or written about it until he opts it in; an attendee outside the vault makes a meeting with reason `attendee`, watched with its brief armed. The real pack calendar: owed to the run after it lands |
| 2 | the brief is delivered once at the start less the lead, promises first, at most the words, no row before; blank with nothing to say | NOT PASSED: G84 (no notice reaches a person) | `at_the_start_less_the_lead_the_brief_is_delivered_once_and_blank_with_nothing_to_say`: the due moment, one record once (none a second before), no row for a blank brief; its text is not decoded. `the_brief_holds_at_most_the_ceiling_promises_first` is on made-up items: no promise is read (no name ties one to an event). In part only |
| 3 | move the event: the old time delivers nothing, the new time once | NOT PASSED: waits for the pack calendar (a test pack stands in its place) and G84 (no notice reaches the Owner) | `move_the_event_after_the_brief_was_armed_and_the_old_time_delivers_nothing_and_the_new_time_delivers_once` proves the timer: no record and no receipt at the old moment, the watch armed again at the new start less the lead, one record there |
| 4 | a landed session writes `held` with the session as its source, once; no question | NOT PASSED: NAMES[source-import], MEET-N1 | nothing of a session is built; `meetings.outcome.record` refuses held and no show (`meetings.evidence_not_landed`). Of the hearing: `a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked` (one stored cancel, its lineage read: the status claim is its one written-from row; no ask, no watch); `a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head` |
| 5 | asked after the grace, once more the next morning, then `unknown` with no ask open; exactly twice across a close, a reopen and a tick | NOT PASSED: G9 (no typed question reaches the Owner) | `with_no_evidence_the_question_is_asked_after_the_grace_once_more_the_next_morning_and_then_rests`: the job's receipts (after the grace, not before the morning's hour, once at it, then settled, twice across a reopen); no question to a person exists |
| 6 | the owner answers `no_show` a day later over a machine's `held`: the owner's is the head, the machine's still read | NOT PASSED: NAMES[source-import], MEET-N1 | `the_owners_newest_answer_is_his_answer_and_his_unknown_after_his_no_show_clears_it` (his newest answer is the head; the withdrawn one is kept as a row); `an_outcome_that_lands_proposed_settles_nothing_and_the_cited_status_is_written_once` (a heard cancel goes over his OLDER unknown, lands proposed, the head stays his); `a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head` (a cancel heard after the Owner's `held` is kept beside it and lands proposed; the Owner's answer stays the head). No believed machine `held` exists |
| 7 | a reader who may not see a note gets a brief without it; a member with no power reads no outcome, brief or draft | NOT PASSED: NAMES[recall-ranking] | `a_member_with_no_power_at_the_events_place_reads_no_outcome_brief_or_draft`: three verbs refused `grant.missing_power` for a member with no power (no draft exists). `the_owners_answer_and_opt_in_sit_at_the_events_place_and_a_reader_not_shown_the_event_reads_neither`: a reader whose Grant reaches a project inside the event's place, not shown the event, reads neither claim by `memory.read_by_kind` or `memory.read_row`; the Owner acting at that project writes neither (`gate.outside_the_place`). In part only |
| 8 | erase the event: outcome and opt-in go; erase a turn a draft rests on: the draft and a brief citing it go | NOT PASSED: NAMES[source-import] (no draft, no turn) | `erase_the_event_and_its_outcome_opt_in_and_watch_are_gone_after_the_erases_ticks` (renamed: it looks after eight ticks, not in the erase's commit): the outcome, the opt-in and the watch are gone and no row of the pack names the event; a scan of EVERY table finds the attendee's address before the erase and in no table after it (the erase's statement and commit are not inspected). `the_erase_of_an_attendee_claim_takes_the_brief_that_copied_its_words`: the erase of the attendee's claim takes the brief (calendar's three-field answer; the key read through Memory). In part only |
| 9 | the losses: the draft held on `model-routing`'s line; the approve held as an outbound send, exactly one message | NOT PASSED: MW-1, NAMES[source-import] (the follow-up is not built) | nothing of the four losses is reached: no verb sends, pays or holds a secret |

Doors proved by the third mend run (the third reading's lines, each test red before its mend):
- calendar's real answer reads: the pack's `AttendeeSaid` is calendar's three fields; the key a brief line cites is
  read through Memory (`calendars_published_answer_with_attendees_reads_field_for_field_in_the_packs_form`; the lineage
  and attendee-erase tests now run against the three-field answer);
- a machine's outcome counts only as this build earns one (`a_claim_a_member_states_through_memorys_generic_door_changes_no_head_arm_or_ask`,
  now with a member's `held` and `cancelled_pre_start` on the machine's basis citing the event's confirmed status):
  the value `cancelled_pre_start`, the writer as below, and the cited status earning that same value again by
  `cancel_earned` at every read;
- a read of calendar with no answer tries again on the core's ladder of refused work (page 12 of the core's news: a
  minute after the first try, doubling, an hour at most, counted from the firing's first moment) and the question
  rests `unknown` once the catch-up window after its moment has ended
  (`a_question_with_no_answer_of_calendar_backs_off_and_rests_unknown_when_the_catch_up_window_ends`: 5 tries in half an
  hour, 31 before); a watch that does not write in its form refuses the hearing instead of passing as done;
- a cancel heard after an Owner's `held` is kept beside it as machine evidence (old
  `calendar/ingest/admission/host_cancel.rs` 366 to 394 through `calendar/outcome/conditional.rs` 189 to 215) and the
  Owner's answer stays the head (`a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head`);
- the Owner's answer and opt-in sit at the event's place
  (`the_owners_answer_and_opt_in_sit_at_the_events_place_and_a_reader_not_shown_the_event_reads_neither`).

What Memory's stamp tells of a claim's writer, and what it does not (the third reading's second HIGH):
- It TELLS the proved writer's id and class (page 09). The pack's own act (its hearing) is written with the pack's
  holder as the writer (`pack_holder(meetings)`, class Outside): no person and no other pack can act as that holder,
  so a claim with that writer was written by this pack's body in an act of its own. An Owner in person is a Human
  writer among the Owners the Gate reads.
- It does NOT tell WHICH VERB wrote the claim: an agent's or a member's `meetings.outcome.record` and the same hand
  through Memory's generic `memory.state_claim` carry one stamp. So a machine's outcome in an agent's or a member's hand
  is written and kept, but counts at no head and settles no watch, until the core tells them apart (CLAIM-KIND-DOOR,
  filed by the lead). Nor does it tell whether a person's accept changed the writer of a claim the pack's job wrote
  (every such claim lands proposed today, MEET-N1: no test has a believed one).

The re-ask's lapse (the second reading of meetings-5, MED at jobs.rs 183): the lapse from the first moment holds only
while no ask was made; the first ask keeps the morning re-ask's own moment on the watch (`re_ask_due_ms`), and the
re-ask's tries on the core's ladder and their catch-up window count from it
(`a_re_ask_whose_read_is_refused_once_is_tried_again_and_asked_a_second_time`, red before: the question rested).

Doors proved by the second mend run (the second reading's HIGH lines, each test red before its mend):
- a claim counts by Memory's stamp, never by the words of its value: a member with `memory.write` states a believed
  `meetings.opt_in` and an "owner's" `meetings.outcome` through Memory's generic door; neither makes a meeting, arms,
  heads or stops the ask (`a_claim_a_member_states_through_memorys_generic_door_changes_no_head_arm_or_ask`). Since
  CLAIM-KIND-DOOR landed (landing 58) that test is a door of the core: each of the member's claims is refused
  `gate.row_of_a_packs_kind`;
- the Owner's answer is refused a second before the end plus the grace, taken at it, corrected a day later
  (`the_owners_answer_is_refused_before_the_end_plus_the_grace_and_taken_from_it`);
- a question armed before the grace was raised is not used up at the old moment and asks at the new one
  (`a_question_armed_before_the_grace_was_raised_fires_at_the_new_moment_not_the_old`); the arms following a change of
  the key at once: NOT PASSED, MEET-N6;
- no answer of calendar is no "no meeting": a firing arms itself again (now on the core's ladder) and asks once calendar answers
  (`a_question_whose_read_of_calendar_gives_no_answer_is_asked_once_calendar_answers`); a hearing whose read of a heard
  event gets no answer is REFUSED, `meetings.calendar_no_answer`: nothing of the stretch is acknowledged (the guide's
  mistake 13), the core tells it again, and the timer follows the move once calendar answers
  (`a_move_heard_while_calendar_gives_no_answer_is_told_again_and_followed_once_calendar_answers`). The price: one
  unanswered event holds back the whole stretch until calendar answers (an answer that never decodes holds it for
  good). A retry of that one event apart, letting the rest go on: NOT PASSED, MEET-N7;
- a proposed event (an import not yet approved) is no meeting and gets no brief
  (`a_proposed_event_is_no_meeting_and_gets_no_brief_until_it_is_approved`, on calendar's form; a real import before and
  after its approval waits for the pack calendar);
- a heard lifecycle cancel goes over silence or an older unknown (`a_heard_cancel_goes_over_silence_or_an_older_unknown_only`);
  beside an Owner's answer it is kept (third run).

Other doors: a job's verb called by hand is refused first, `meetings.job_only`, alike for a watched key and for none
(`a_call_by_hand_of_the_jobs_is_refused_alike_for_a_watched_key_and_for_none`); each firing reads the event again and runs
one shared test (`a_firing_at_its_old_moment_after_a_move_or_a_cancel_writes_nothing_and_counts_no_ask`); a machine's
outcome is earned only by a row that is evidence of it about this event
(`a_machines_outcome_is_earned_only_by_a_row_that_is_evidence_of_it_about_this_event`).

The four every pack owes: installed and used with no step by hand (every test: `install`, the Owner's calls, ticks; the
Grants a test gives are the Owner's own `grant.give`); a close, a reopen and a tick give the same result once (sentence
5's test); a second reader who must not see does not see (sentence 7's test, in part); an erase reaches everything with
the pack's body switched off (sentence 8's test).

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

Rules each port kept (each a property or a case in `src/tests.rs`): the Owner's answer only from the end plus the grace
(old `calendar/meeting/mod.rs`, `CalendarCheckInDue`); a heard cancel over silence or an older `unknown`, never over
a machine's held or no show, a newer claim or itself (`calendar/outcome/conditional.rs` 219 to 245), and kept beside an
Owner's answer as the old imported cancel was (`calendar/outcome/conditional.rs` 189 to 215); a key's
value outside the old range reads as its default (word cap 1 to `u32::MAX`, windows 1 to 2^53 - 1, the hour 0 to 23:
`calendar/prep/setting_keys.rs` 19 to 69); silence is `unknown`; elapsed time earns nothing;
a cancel earns `cancelled_pre_start` only before the start; the owner's answer other than `unknown` is the head over
every machine claim; an owner's `unknown` (a reschedule) answers nothing and later evidence settles it; the head is
the max by (owner's answer, recorded moment, claim id), the same on every machine; the owner's newest answer withdraws
his earlier ones (property test); the question is due only for a
meeting, not cancelled, with no outcome claim; the brief's ranking (section, newest first, id), the ceiling spent
top-down with a partial cut, blank when nothing survives; the brief's moment is none before the epoch; the re-ask on
the next local day at the hour, the offset read at both ends (`plan_check_in_re_ask`, line for line); an all-day,
floating, cancelled, backward or proposed event is no meeting; `external_only` off gives every such event a brief, a
solo one included, as the old policy had it (`calendar/prep/wake.rs` 73 to 89: "an internal-only or solo EVENT arms
only on an explicit opt-in ... or vault-wide by clearing external_only").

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
The erase of `calendar`'s event takes the two claims (their key begins with the event; both also name the event as
their source) and the watch row (declared `goes_with(calendar.event)`, keyed `<event stored id>/watch`; once erased
that key stays shut, and a new event has a new id). A brief's record names the event's row AND the attendee claim of
each of its lines as its sources: the erase of either takes it, and a line whose words cannot be cited is not written.
The watch row holds ids, times and counts: no word. Nothing of this pack stays.

## Not done, each with its reason
- NOT DONE in the sixth run, by the lead's order (each stays as the second reading of meetings-5 has it): MEET-N6 (arms
  following a changed Setting, jobs.rs 145); MEET-N7 (the place of a hearing's enqueued work); G9 (the typed question);
  the follow-up MW-1 (declaration.rs 90, forms.rs 191); the machine heads (writes.rs 130: a machine claim is chained
  on, nothing earlier withdrawn); meeting_test.rs 55 (campaign and commitment reasons) and 62 (external only off arms
  an empty event).
- Done in the eighth run: the stated cancel's lineage asserted in its test (main.rs 347 of the reading; Memory's
  lineage row, read with core-memory, a dev-dependency); test #8 (main.rs 307) in part: every table is scanned for
  the seeded words, the erase's statement or commit is not inspected and no turn or draft is seeded (the follow-up).
- NOT DONE for lack of minutes: the carried LOW and MED lines
  the reading lists as NOT MENDED or HALF besides those above (reads.rs 93 publisher stamp, mod.rs 138 every
  `calendar.` refusal read as absent, the Owner's zone, rested_keep, first occurrence, promise ranking, the record's
  undo, the non-home arm, the scans, the example verbs of the stand-in, the first-name addresses).
- The hearing's claim id (the second reading of meetings-5, HIGH at body/jobs.rs 268). Since CLAIM-KIND-DOOR landed,
  NO PERSON can make a row stand at that id through the core's verbs: `memory.state_claim` of a `meetings.` kind and
  `memory.archive` of a `meetings.outcome` claim are refused `gate.row_of_a_packs_kind`, the Owner included (test
  `the_core_refuses_a_claim_at_the_hearings_id_and_an_archive_of_the_hearings_claim`). What a person can still reach:
  `memory.restore` and an entity's delete pass the core's claim door (page 22, OPEN), but a restore needs an archived
  claim no person can now make, and a deleted or erased claim is passed over by the hearing (`memory.row_deleted`,
  `memory.row_erased`, `memory.not_shown`). What stays OPEN is only a row of the PACK'S OWN at the id that the hearing's
  view does not give: since TAKEN-ID-NOT-GIVEN landed (landing 60), Memory's `state_claim` answers such an id
  `memory.id_taken` (or `memory.not_shown`) to the body before anything is drafted, and the hearing passes over both
  words as it passes over the three above: it is done once with nothing stated and the stretch is not told again.
  The pack's own route to such a row is closed too: `meetings.outcome.record` is stated at the FIRST CITED status
  row's place (the place the hearing states the same id at), never at the caller's place; a record called at a place
  that does not hold that row is refused by the Gate itself, `gate.outside_the_place`, before anything is written
  (`an_owners_record_at_another_place_leaves_the_hearing_done_once_and_its_stretch_not_told_again`). Of the two mends
  the brief allowed, this one: the Gate already judges whether the caller may write at that place (page 02, rule 1),
  so the pack adds no second judgement and no word of its own. A reader of the caller's place who is not shown the
  event reads no outcome (`a_reader_of_the_callers_place_not_shown_the_event_reads_no_recorded_outcome`).
  WHAT A PERSON CAN STILL REACH: nothing at the hearing's id through the core's verbs or the pack's own; an Owner's
  record at the event's place before the hearing states the SAME claim the hearing would, and the hearing then sees it
  as live and states nothing. No test makes a row of the pack's own at the hearing's id that the hearing's view does
  not give: in this build no verb of the pack's makes one (a record at a started project, before this mend, was given
  to the hearing's view; tried on the builders' machine), so the passed-over words have no door test of the pack's.
  Its twin is mended the same way (the eighth run): `meetings.watch` writes its watch row at the EVENT's place, the
  place the hearing writes the same key at, never at the caller's; a watch called at a place that does not hold the
  event is refused by the Gate, `gate.outside_the_place`, before anything is written
  (`a_watch_is_written_at_the_events_place_and_a_reader_of_the_callers_place_reads_none`). Every other write of the
  pack stands at a row's place: the firings and the settle at the watch row's, the record at the cited row's, the
  answer and the opt-in at the event's.
- The same status heard twice has no test: an archive and a restore of the status claim is not told to the hearing in
  this build, and no other route was found; the code path is the same match.
- The follow-up (draft, discard, approve; the kind `meetings.follow_up`; `meetings.drafted`): NOT STARTED
  (NAMES[source-import], MW-1).
- `meetings.brief.withdraw`: takes back a notice (G84), which does not exist; not declared.
- The typed question (G9) and the notice of a brief (G84): the jobs count and end in their receipt words.
- The brief holds the attendees as said, each with its own claim cited; the old held the decoded words of an open
  promise the reader is involved in (`calendar/prep/pack.rs` 403 to 439, fixes 7840 and 9650), and threads from recall:
  no read of the promises tied to an event exists today (`commitments` ties a promise to a task), and
  `NAMES[recall-ranking]`. OPEN.
- A heard change whose read gives no answer refuses the hearing and is told again with its whole stretch; a retry of
  that one event apart (work of its own reading at the heard row's place) waits for MEET-N7. OPEN.
- The arms follow a change of the lead or the grace only at their firing (an early firing arms again): MEET-N6. OPEN.
- A watch for every occurrence of a series: today the first (`EventSeen::span_utc`); cost: a read of
  `calendar.occurrences` by page and a watch row per occurrence. OPEN.
- The Owner's zone at the re-ask hour: the offset is calendar's at the event's start (BOOK-N1). OPEN.
- The re-ask's due times as old `calendar/inbox_card.rs` 475 to 515 (the rested card kept for `rested_keep_secs`
  apart from the rest itself) wait for G9: there is no card to keep. OPEN.
- A watch made on a paired machine that is not the home: its jobs are armed there and do not fire (the guide's mistake
  17; PACK.md says so). OPEN.
- The watch row declares no reader rule (read by this pack's body alone); a job's verb called by hand is refused before
  any lookup, so no caller learns of it.

## Calls that may be held (landing 61, `ActInput::binds`)
No call of this pack may be held: its only inner calls are `calendar.read` and `calendar.occurrences`, both reads by
calendar's published names; it calls no send, push, paid verb or the hub (`model.generate`), and no body binds a row
(`BoundEnvelope::of_row`). So no call names rows in `binds`, and FOLD-HUB-BOUND-ROW does not reach it. The follow-up
(its draft on `model-routing`, its approve as an outbound send) will name its rows and the place's `model.fill` turn
when it is built.

## The names other packs lean on
`crm` reads `meetings.outcome`: a claim on the event, value `<outcome>;<basis>;<recorded at, UNIX seconds>`; the head
rule above; or the read `meetings.outcome.read`. The whole list is in `NAMES.md` of the builder's hand-in; the
constants are in `src/lib.rs`, the forms in `src/forms.rs`.

## Choices marked in the code
`CHOICE[MEET-2]` the outcome is `meetings.outcome`. `CHOICE[G81]` the arming of the guide replaces the host's pass.
MEET-1 (the landing is `source-import`'s) and MEET-5 (the recipe's rule) belong to the follow-up, not built.
