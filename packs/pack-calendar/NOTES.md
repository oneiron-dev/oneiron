# pack-calendar: notes of the first build

Three numbers, from `tools/crate_seconds.sh pack-calendar`, three runs at the last commit of code on the builders'
machine (shared, load 27 to 50): `cargo check -p pack-calendar` after a warm one-line edit 0.57, 0.59 and 1.29 s;
`cargo test -p pack-calendar` 4.0, 4.1 and 4.5 s (51 tests: 35 in the crate, 16 through the base host); 8,787 lines
of Rust in the crate, tests and the pure modules of the earlier port included (`PORTED.md` lists those modules; this
build added 2,302 lines of code and 893 of tests). The first three runs of this build, 226 lines fewer and at load 35
to 45, gave 0.37 to 0.55 s and 2.5 to 3.0 s: the spread is the machine's load.

## What the pack is in this build

An event is an Entity of Memory's (label: the summary; document: the description; fields `uid`, `revision`,
`start_utc`, `end_utc`). Every fact of it is a Claim whose kind is its predicate (`claim_text.rs` is the text of each
value). One UID at one place is one event: the id is a fingerprint of place and UID (`// CHOICE[CAL-1]`). A write of
an event is one batch: the entity, the claims that are new, and the close of each claim that no longer stands.
Occurrences and busy time are worked out at each read from the believed claims and never stored.

An import states what it brings as an import, so Memory holds every claim of it for approval. The event's outside
words (its summary, its description) wait in its kept calendar text and are written to the event only by
`calendar.review.settle`, in the commit that accepts the claims. The review is Memory's hold at birth and one settle
for a system: the pack keeps no review rows of its own.

Who may replace what a person stated, kept in the body: a put by an agent over an event a person wrote is refused
whole (`calendar.persons_word`; `owed::an_agents_put_over_an_event_a_person_wrote_is_refused_and_the_event_stands`),
because the event's row carries its words and its span, which no claim's approval holds back; a status or a
passport written by an agent or by the pack's own job closes no claim a person stated; and
`calendar.review.settle` answers only for claims an import stated, never for a claim that waits for another
reason. The last two are read off the claims' stored writer and source and have no test of their own yet.

## The gate (the brief `calendar.md`, section 6), sentence by sentence

| # | Result | Test (in `tests/calendar/`) or the reason |
|---|---|---|
| 1 | PASSED | `gate::event_put_twice_with_one_uid_in_one_place_gives_one_event_a_put_with_no_origin_is_refused_and_read_returns_the_wall_time_the_zone_and_the_rule_word_for_word` |
| 2 | PASSED | `gate::a_weekly_series_with_one_exception_and_one_cancelled_occurrence_occurrences_and_busy_over_a_window_give_the_right_spans_and_no_occurrence_row_and_no_busy_row_exists_on_disk` |
| 3 | PASSED | `gate::calendar_import_of_a_file_from_a_new_source_lands_its_events_proposed_review_settle_accepts_them_in_one_answer_and_the_events_move_in_that_commit_and_a_second_import_of_the_same_text_writes_nothing`. Stricter than the sentence: EVERY import lands proposed, also from a source settled before (request CAL-N1). |
| 4 | PASSED, with the review on | `gate::through_a_test_filler_of_calendar_wire_a_pull_lands_an_event_with_its_passport_the_event_absent_from_the_next_whole_view_is_cancelled_with_the_basis_absent_and_not_said_by_the_organiser_seen_again_it_is_live_and_a_refused_login_pauses_the_account_and_cancels_nothing`. The Owner settles what each pull brought: a pull that needs no person waits for CAL-N1. The filler is a test pack, not a wire (below). |
| 5 | NOT PASSED | `calendar.push` is not built (not started). No need of the core is known for it yet. |
| 6 | NOT PASSED | `calendar.invite.send` is not built (not started). Three things stand before it: mail's draft carries text only, no calendar part (a need on pack-mail, said to the lead); how a body learns that a Grant names a recipient is not in the contract as read in this run; the outcome of mail's send reaches this pack only as a heard change of mail's row, whose read is ruled not passed for all packs (C-9). |
| 7 | NOT PASSED: G36 | The rung "Busy times" given to a contact needs G36. The second half is PASSED: `owed::a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event`. |
| 8 | PASSED | `gate::erase_an_event_its_claims_its_passports_and_its_kept_calendar_text_are_gone_in_the_erases_commit_and_an_event_found_in_talk_goes_when_its_sources_are_erased` |
| 9 | PART | `gate::the_losses_a_cancel_is_a_claim_and_the_row_stays_and_no_row_of_the_pack_holds_a_login`: data with no copy, and no login in a row of the pack. Money leaving and a secret leaving through a send are not reached: nothing of this build sends. |

The four every pack owes, in `tests/calendar/owed.rs`: `installed_and_used_with_no_step_by_hand`;
`close_reopen_and_tick_give_the_same_result_once`;
`a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event`;
`an_erase_reaches_everything_with_the_body_switched_off`. Beside them: the armed pull fires as the pack's own act;
the cases of an account; the rules of a put by origin; an agent's put over a person's event; the old import's
rules of absence and of a bad value; the ceiling of a window read (in `gate.rs`).

## Old lines each piece stands for

Old paths are relative to the old repository at fc850abbb26; `C/` is `crates/oneiron/src/calendar/`.

| New file (lines) | Old files it stands for (lines) | Read in this run |
|---|---|---|
| `body/event.rs` (542) | `C/origin.rs` (635), `C/door.rs` (91), the two read lanes of `C/query/facts.rs` (about 360), `C/query/passport.rs` (116) | `origin.rs`: its `validate` and its list of refusals; the others not opened |
| `claim_text.rs` (198) | the encode and decode of `C/claims/codec.rs` (about 450 of 645), `C/claims/predicates.rs` (161) | not opened: the fields are those of the ported value forms |
| `body/window.rs` (188) | `C/query/service.rs` (398), `window.rs` (357), `pages.rs` (267), `mod.rs` (61), `requests.rs` (10) | not opened |
| `body/import.rs` (264) | `C/ingest/admission.rs` (774), `admission/absence_sweep.rs` (122), `recurrence.rs` (151), `source_events.rs` (144), `import_claim.rs` (191), the reconcile half of `property_claims.rs` (about 120), the old file of the first import's review under `C/ingest/` (679), `C/ingest/door.rs` (307), the index and revise half of `C/passport/feed_diff.rs` (about 280) | `absence_sweep.rs`, `recurrence.rs` and `preflight.rs` whole; of `admission.rs` the comments that state its rules, to line 562, and of `host_cancel.rs` the imported cancel's; the rest not opened |
| `body/wire.rs` (176) | `C/ingest/poll.rs` (726), `calendar_source.rs` (315), `feed_door.rs` (525), `fetch.rs` (244), `C/setting_keys.rs` (243), and the dropped server loops (878) | not opened (REWRITE: the brief's cases) |
| `lib.rs`, `declaration.rs`, `forms.rs`, `body/mod.rs` (934) | `C/mod.rs` (443), the old verb forms (1,155) and record forms (343) of the calendar | not opened (REWRITE) |

The 2,302 new lines stand for about 9,800 old ones. A SECOND READING MUST COMPARE the files marked "not opened":
this build wrote them from the brief's "kept" lines and from the ported pure modules, under the clock.

Rules of an old file kept as tests: `C/origin.rs` `validate` (an empty name, a found event with no evidence or with
a recurrence, a hand-made event with evidence, an imported event with no source, a reversed time):
`owed::a_put_keeps_the_rules_of_its_origin_and_refuses_an_empty_name_and_a_reversed_time`. Absence by the pair of
recurrence id and UID (`absence_sweep.rs`): each event is keyed by its own UID, a detached occurrence by its series'
UID and the start it replaces, and the sweep compares those keys.

Rules of the old import (`C/ingest/admission.rs`, its comments at lines 97, 178, 415, 456 and 547; `preflight.rs`;
`host_cancel.rs` line 21) kept as one test, `owed::an_absence_is_the_weakest_evidence_and_one_bad_value_refuses_the_whole_text`:
a whole view flips only the omitting system's passport, and the event is cancelled only when every inbound passport
that stands reports absence; an absence replaces no cancel of another basis; a live revision ends an absence's
cancel and no other, and nothing writes "confirmed" over an organiser's or an owner's cancel; a value out of
bounds in any event refuses the whole text before anything is written. A pull whose text does not read or holds
such a value changes nothing, keeps the word on the account's row and arms the next pull.

Rules NOT carried, each with its reason:
- `admission.rs` line 469, "claims owned by other sources are untouched": the facts of an event are one set, not one
  for each source. Where two systems carry one event, the revision settled last says its facts.
- `admission.rs` lines 215 to 260, a provider's tombstones: the port's listing has `gone`, and no pull reads it
  (every pull asks a whole view). The dating of a cancel by the source's first report (`cancelled_since`) is not kept.
- `absence_sweep.rs`, `only_uids` (a sweep that names some UIDs) and the pack-source branch: no caller of this
  build names UIDs; the old "pack calendar source" is a connector pack now.
- `recurrence.rs`, "a recurrence exception has no master" as a refusal: a detached occurrence whose master the text
  does not carry lands with its master's id as the id rule gives it, and masks nothing until the master lands.
- `C/ingest/admission.rs` lines 342 to 412 and `host_cancel.rs`: the two calls up into booking are not carried
  (`// CHOICE[CAL-3]`: the pack calls no pack above it; booking hears the change).
- The numbered fixes of `admission.rs` (11997, 12559, 22385): 11997 is the dropped cap; the other two guard the pack
  calendar source and the booking writer, which are not in this pack. Not read line by line: for the second reader.
- The receipt and the visits of a read (`C/query/facts.rs` 770 to 963): the Gate's receipt stands for them.

## What stays after an erase, and why

- Of an erased event: nothing. Its row, its claims (its passports among them), the edits of its document, its kept
  calendar text, its lineage and its index entries go in the erase's commit (sentence 8 reads the commit's receipt
  and then every stored row).
- `calendar.account`: one row for each attached account, with its connector's name, its system's name and the
  calendar's path at the service. No erase reaches it; it holds no word of an event; `calendar.account.detach`
  deletes it. A system's name or a calendar's path can hold an address a person typed: detach the account to remove it.
- The key of a kept text ends in a fingerprint of the system's name, not the name: a key outlives its row in the
  mark of an erase.
- The Gate keeps the answer of a write: every write of the pack answers ids, counts and states.
- Known limits of the core met here, not filed again: an import that is HELD for an ask keeps its input (the
  calendar text) in the Gate's row past an erase of the event (TAG-N8); a row a body deletes (a detached account)
  comes back from a second machine at the next exchange.

## What is NOT done, each with its reason

- `calendar.invite.send`, `calendar.push`: not started (the gate table says what stands before each). The names and
  the forms of the invitation stay in `lib.rs` and `forms.rs` for the packs that will call it; the verb, its kind
  and its key are NOT declared, since no code ends in them.
- The port's members `discover`, `put`, `remove`, `look_up` are declared with their forms (a connector's builder
  reads them) and no verb of this build calls them.
- `calendar.search`, `calendar.titles`, `calendar.passport.read`, `calendar.import.revert`,
  `calendar.account.pause`: not built. `calendar.read` gives an event's passports.
- The Setting `calendar.first_import.review` (risky) is not declared: the review cannot be switched off, because
  every claim an import states is held by Memory (CAL-N1). `calendar.inbound_screen.enabled` and the screen are not
  built. `calendar.search.page_size` and `calendar.invite.requires_agreement` belong to verbs that are not built.
- The rungs "Event titles" and "Busy times" for an audience (G36). `disclosure_rung.rs` is ported and not called.
- Hearing mail's messages that carry a calendar part: the hearer's read is ruled not passed for all packs (C-9).
- The check of an account's system against the names the keystore holds (the old pull request 10347): the contract
  shows a body nothing of what the keystore knows; `C/passport/masked_key.rs` is not ported.
- The late echo of the vault's own text (the old pull request 10364) is a part of `calendar.push`.
- A window read walks a window in slices of 35 days, 14 slices a page (`next` names the next page), and a series
  inside one slice with the unpaged walk. It first walks each series' slice as a page under 100,000 steps (the old
  scan check) and refuses a series that ends the budget (`calendar.series_too_dense`). It does NOT page inside a
  slice with a cursor: one such series refuses the read at its place until it is cancelled or erased.
- Civil time in `calendar.occurrences` (the old read service's rule at its lines 280 and 309, FIX 17869): the old
  read named the days or the wall times of a floating or all-day occurrence and gave NO instant
  (`occurrences::civil_occurrences_named`, ported, not called). This read answers instants for every occurrence. For
  a lone floating event, and a lone all-day event with no zone of its own, they are its wall time and its days in
  the zone the caller names. For an all-day or floating SERIES, and an all-day event that names its own zone, they
  are the span the ported projector places (its zone's days, else every zone's reach, from UTC+14 to UTC-12): right
  for busy, which keeps all of it busy, and NOT the occurrence's own hours. A caller reads `all_day` and does not
  take such instants as hours. Naming the civil days needs one more field of `OccurrenceSeen`: not made in this run.
- A window whose first second lies after its last is refused (`calendar.bad_value`); the old read ordered such a
  range and answered it.
- Every pull fetches every listed resource; the listing's revisions (ETags) are not compared yet. The import's
  passport then finds what is unchanged, so nothing is written twice, but the connector is asked for more.
- An event sealed by its owner: every row is written at the private level; a sealed level is not offered (CLIP-N4).
- `calendar.successor`: the claim is named and read; no verb writes one (`series/reseed.rs` is ported, not called).
- The count of attendees of one put and the bytes of a summary or a description have no ceiling of the pack's own.
- The first import after a move from the old engine updates every event once: an event's content hash is the
  core's file hash, not the old one (one hashing mechanism).
- Two machines: nothing of this build was run on a second machine.

## The tests' filler of `calendar.wire`

`tests/calendar/wire_filler.rs` is a test pack that fills `list` and `fetch` inside the vault. It answers the
port's forms as a CalDAV collection is listed and read (hrefs with their ETags; a whole view when no cursor is
given; one VCALENDAR for each UID; a refused login names no resource), from a row a test sets. It speaks no HTTP and
holds no login, and the old wire's files were not opened for it: the shapes are the port's own forms. A connector
pack declares its requests and proves them against a service on loopback.

## Requests to the core

`CORE-CHANGE-REQUESTS.md`: CAL-N1 (an import of an admitted source lands approved; today every import and every
claim of the pack's own job is held) and CAL-N2 (the Gate's check refuses one joined move over an entity that
stands; the body uses two kinds of move there). Known by their ids and not filed: G36, C-9, TAG-N8, CLIP-N4, BOOK-N1.

## Outside crates

`icalendar` 0.17.15, `rrule` 0.14.0, `tz-rs` 0.7.3, `jiff-tzdb` 0.1.8, `chrono` 0.4 (no default features): the old
code's, at the versions the lock file held before this build (a fresh resolve had moved `icalendar` and `uuid`
forward; both were pinned back). The lint reads `chrono` as a clock crate (soft): the pack reads no clock. The
zone data stays in this pack alone until the contract shows civil time (BOOK-N1), so `calendar.busy` and
`calendar.occurrences` answer in a zone the caller names, with the wall time and the offset of each instant.

## The names others lean on

- Verbs: `calendar.read`, `calendar.occurrences`, `calendar.busy`, `calendar.event.put`, `calendar.event.cancel`,
  `calendar.import`, `calendar.review.settle`, `calendar.account.attach`, `calendar.account.detach`, `calendar.pull`.
  Forms: `forms.rs`, field by field. Every verb acts at the call's place.
- Named, not declared yet: `calendar.invite.send` (`forms::InviteArgs`, `InviteOutput`).
- The event: kind `calendar.event` in Memory's entity table. Its id: the entity id of the origin
  `Id::of("calendar.uid", [the place in postcard, the UID])`. A detached occurrence's own UID is
  `<series UID>/<original start in UNIX seconds>`.
- The claims: `calendar.origin`, `calendar.time_kind`, `calendar.wall_time`, `calendar.tz`, `calendar.rrule`,
  `calendar.series_master`, `calendar.series_exception`, `calendar.successor`, `calendar.attendee`,
  `calendar.meeting_link`, `calendar.status`, `calendar.passport`; the text of each value is in `claim_text.rs`.
  Build only on a claim that is believed: a claim that waits for the review is proposed.
- The port `calendar.wire`: `discover`, `list`, `fetch`, `put`, `remove`, `look_up`, each `Reach::Inside`; the
  account's row names the pack that fills it. An account's id:
  `Id::of("calendar.account", [the place in postcard, the connector's name, the system])`.
