//! One test per sentence of the pack's gate (the brief `calendar.md`, section 6), named as the sentence.

use crate::set_up::*;
use core_pack_api::rows::memory::TABLE_CLAIM;
use pack_calendar::forms::{EventPut, OriginSaid, TimeKindSaid};
use pack_calendar::{kinds, verbs, words};
use proofs_host::refused;

/// Sentence 1.
#[test]
fn event_put_twice_with_one_uid_in_one_place_gives_one_event_a_put_with_no_origin_is_refused_and_read_returns_the_wall_time_the_zone_and_the_rule_word_for_word() {
    let mut vault = opened();
    let first = put(&mut vault, &standup());
    assert!(first.created && first.revision == 1, "{first:?}");
    let again = put(&mut vault, &EventPut { summary: "weekly stand-up, room 2".into(), ..standup() });
    assert_eq!((again.event, again.created, again.revision), (first.event, false, 2), "the same UID at the same place is the same event, written again");
    let before = stored_content(&mut vault);
    let same = put(&mut vault, &EventPut { summary: "weekly stand-up, room 2".into(), ..standup() });
    assert_eq!((same.event, same.revision), (first.event, 2), "a put that says nothing new writes nothing");
    assert_eq!(stored_content(&mut vault), before, "no row's body and no row's version changed by the put that says nothing new");
    assert_eq!(stored_events(&mut vault), 1, "one event row on disk");
    // The same UID at another place is another event.
    let other: pack_calendar::forms::EventPutOutput = done_as(vault.owner_answer(verbs::EVENT_PUT, &standup(), elsewhere()));
    assert!(other.created && other.event != first.event);

    let no_origin = vault.owner_answer(verbs::EVENT_PUT, &EventPut { origin: None, uid: Some("no-origin-0001@example.com".into()), ..standup() }, home());
    assert_eq!(refused(no_origin).word, words::ORIGIN_REQUIRED);
    assert_eq!(stored_events(&mut vault), 2, "the refused put made no event");
    let another_origin = vault.owner_answer(verbs::EVENT_PUT, &EventPut { origin: Some(OriginSaid::Imported), ..standup() }, home());
    assert_eq!(refused(another_origin).word, words::BAD_VALUE, "an event keeps the origin it was made with");

    let seen = read(&mut vault, first.event);
    assert_eq!((seen.start, seen.end), (clock(2026, 3, 2, 9, 0), Some(clock(2026, 3, 2, 9, 30))), "the wall time as it was said");
    assert_eq!(seen.zone.as_deref(), Some(BERLIN));
    assert_eq!(seen.rrule.as_deref(), Some(WEEKLY_ON_MONDAY), "the rule word for word");
    assert_eq!((seen.origin, seen.time_kind, seen.uid.as_str()), (OriginSaid::Native, TimeKindSaid::Zoned, STANDUP_UID));
    assert_eq!((seen.summary.as_str(), seen.description.as_str()), ("weekly stand-up, room 2", "what each of us does this week"));
}

/// Sentence 2.
#[test]
fn a_weekly_series_with_one_exception_and_one_cancelled_occurrence_occurrences_and_busy_over_a_window_give_the_right_spans_and_no_occurrence_row_and_no_busy_row_exists_on_disk() {
    let mut vault = opened();
    let (master, moved, _dropped) = standup_with_one_exception_and_one_cancelled_occurrence(&mut vault);
    let before = stored_content(&mut vault);

    let found = occurrences(&mut vault, BERLIN);
    let starts: Vec<_> = found.items.iter().map(|item| (item.event, item.start.utc, item.end.utc)).collect();
    // 2 March 09:00 CET; 9 March moved to 10 March 14:00; 16 March cancelled; 23 March; 30 March 09:00 CEST.
    let half_hour = 30 * 60 - 1;
    let expected = vec![(master, 1_772_438_400, 1_772_438_400 + half_hour), (moved, 1_773_147_600, 1_773_147_600 + half_hour), (master, 1_774_252_800, 1_774_252_800 + half_hour), (master, 1_774_854_000, 1_774_854_000 + half_hour)];
    assert_eq!(starts, expected, "the series, its moved occurrence in place of 9 March, and nothing on 16 March");
    assert_eq!(found.next, None, "the window is walked to its end");
    // The answer is in the zone the caller named: the wall time and the offset of each instant.
    let (first, last) = (found.items[0].start, found.items[3].start);
    assert_eq!((first.wall, first.offset_minutes), (clock(2026, 3, 2, 9, 0), 60));
    assert_eq!((last.wall, last.offset_minutes), (clock(2026, 3, 30, 9, 0), 120), "after the clocks change the stand-up is still at nine");
    let in_tokyo = occurrences(&mut vault, "Asia/Tokyo");
    assert_eq!((in_tokyo.items[0].start.utc, in_tokyo.items[0].start.wall, in_tokyo.items[0].start.offset_minutes), (1_772_438_400, clock(2026, 3, 2, 17, 0), 540));

    let spans: Vec<_> = busy(&mut vault, BERLIN).spans.iter().map(|span| (span.start.utc, span.end.utc)).collect();
    assert_eq!(spans, expected.iter().map(|(_, start, end)| (*start, *end)).collect::<Vec<_>>(), "busy is the same four half hours, merged, with no id and no title");

    // The reads left their receipts (the Gate's rows) and nothing else: no row of the pack's, none of Memory's.
    let after = stored(&mut vault);
    assert!(!before.is_empty());
    let content: Vec<_> = after.iter().filter(|(key, _)| is_content(key)).map(|(key, row)| (key.clone(), row.body.clone(), row.version())).collect();
    assert_eq!(content, before, "the reads stored no row of the pack's and none of Memory's, and wrote none again: keys, bodies and versions are as before");
    assert!(after.iter().all(|(key, _)| !key.table.as_str().contains("occurrence") && !key.table.as_str().contains("busy")), "no occurrence row and no busy row exists on disk");
}

/// Sentence 3.
#[test]
fn calendar_import_of_a_file_from_a_new_source_lands_its_events_proposed_review_settle_accepts_them_in_one_answer_and_the_events_move_in_that_commit_and_a_second_import_of_the_same_text_writes_nothing() {
    let mut vault = opened();
    let landed = import(&mut vault, team_file(0, "quarterly review"), false);
    assert_eq!((landed.landed, landed.proposed, landed.unchanged, landed.refused), (2, 2, 0, 0), "{landed:?}");
    let (review, offsite) = (event_of(REVIEW_UID), event_of(OFFSITE_UID));
    // Proposed: read for the review and not built on. The outside words are in the kept text alone.
    let waiting = read(&mut vault, review);
    assert!(waiting.proposed && waiting.summary.is_empty() && waiting.description.is_empty(), "{waiting:?}");
    assert!(waiting.passports.iter().all(|passport| !passport.admitted) && waiting.passports.len() == 1);
    assert!(occurrences(&mut vault, BERLIN).items.is_empty(), "no window holds an event that waits");
    let holding = vault.tables_holding(b"quarterly review");
    vault.reopen();
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("calendar.source_text")), "the words wait in the kept text alone: {holding:?}");

    // One answer for the named list; the events move in that commit.
    let list: pack_calendar::forms::ReviewList = owner(&mut vault, verbs::REVIEW_LIST, &pack_calendar::forms::ReviewRef { system: FILE.to_owned() });
    let answer = vault.owner_answer(verbs::REVIEW_SETTLE, &pack_calendar::forms::SettleArgs { system: FILE.to_owned(), accept: true, reviewed: list.version }, home());
    let core_gate::CallAnswer::Done { output, receipt } = answer else { panic!("the settle was not applied: {answer:?}") };
    let settled: pack_calendar::forms::SettleOutput = proofs_host::decode(&output);
    assert_eq!(settled.events, 2, "{settled:?}");
    // The ONE commit of the settle moved both events and their claims: its receipt names each event's row and
    // claims of each.
    for event in [review, offsite] {
        assert!(receipt.changed.contains(&entity_key(event)), "the settle's receipt names the event's row");
        assert!(receipt.changed.iter().any(|key| key.table == TABLE_CLAIM && key.key.starts_with(&event.to_stored())), "and claims of that event");
    }
    let moved = read(&mut vault, review);
    assert!(!moved.proposed, "{moved:?}");
    assert_eq!((moved.summary.as_str(), moved.description.as_str()), ("quarterly review", "bring the figures of the quarter"));
    assert_eq!((moved.origin, moved.start, moved.zone.as_deref()), (OriginSaid::Imported, clock(2026, 3, 4, 10, 0), Some(BERLIN)), "the time as the text said it");
    assert_eq!(moved.span_utc, Some((1_772_614_800, 1_772_614_800 + 3_599)), "ten to eleven in Berlin, on the UTC clock");
    assert!(moved.passports.len() == 1 && moved.passports[0].admitted && moved.passports[0].system == FILE && moved.passports[0].uid == REVIEW_UID);
    let found: Vec<_> = occurrences(&mut vault, BERLIN).items.iter().map(|item| (item.event, item.start.utc)).collect();
    assert_eq!(found, vec![(review, 1_772_614_800), (offsite, 1_773_306_000)], "both events are in the window now");

    // A second import of the same text writes nothing.
    let before = stored_content(&mut vault);
    let replay = vault.owner_answer(verbs::IMPORT, &pack_calendar::forms::ImportArgs { system: FILE.to_owned(), text: team_file(0, "quarterly review"), whole_view: false }, home());
    let core_gate::CallAnswer::Done { output, receipt } = replay else { panic!("the replay was not applied: {replay:?}") };
    let again: pack_calendar::forms::ImportOutput = proofs_host::decode(&output);
    assert_eq!((again.landed, again.updated, again.proposed, again.unchanged), (0, 0, 0, 2), "{again:?}");
    let written: Vec<_> = receipt.changed.iter().filter(|key| is_content(key)).collect();
    assert!(written.is_empty(), "the replay's receipt names no row of the pack's and none of Memory's: {written:?}");
    assert_eq!(stored_content(&mut vault), before, "no row's body and no row's version changed");

    // A newer revision waits beside the admitted one and leaves the event as it was, until it is settled.
    let newer = import(&mut vault, team_file(1, "quarterly review, moved to the large room"), false);
    assert_eq!((newer.updated, newer.unchanged), (1, 1), "{newer:?}");
    let still = read(&mut vault, review);
    assert_eq!((still.summary.as_str(), still.proposed), ("quarterly review", true));
    settle(&mut vault, true);
    let now = read(&mut vault, review);
    assert_eq!((now.summary.as_str(), now.proposed, now.passports.len(), now.passports[0].revision), ("quarterly review, moved to the large room", false, 1, 1));
}

/// Sentence 8.
#[test]
fn erase_an_event_its_claims_its_passports_and_its_kept_calendar_text_are_gone_in_the_erases_commit_and_an_event_found_in_talk_goes_when_its_sources_are_erased() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    let mut vault = opened();
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    let (review, offsite) = (event_of(REVIEW_UID), event_of(OFFSITE_UID));
    // First, where the event's content sits: its row, its claims (the passport among them) and its kept text.
    let rows = stored(&mut vault);
    let of_review = |rows: &[(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)], table: &str| rows.iter().filter(|(key, _)| key.table.as_str() == table && key.key.starts_with(&review.to_stored())).count();
    // One row keeps the admitted text; the row of the revision that waited is its terminal state, with no content.
    let texts = rows.iter().filter(|(key, _)| key.table == kinds::SOURCE_TEXT && key.key.starts_with(&review.to_stored())).filter_map(|(_, row)| row.read_in_form::<pack_calendar::forms::SourceTextRow>().ok()).filter(|row| row.kept.is_some()).count();
    assert!(of_review(&rows, "memory.entity") == 1 && of_review(&rows, "memory.claim") >= 5 && texts == 1, "the event, its claims and its kept text are stored");
    assert!(rows.iter().any(|(key, row)| key.table == TABLE_CLAIM && row.kind == kinds::PASSPORT && key.key.starts_with(&review.to_stored())), "its passport is a claim about it");

    // EVERY key that stood under the event before the erase: its row, each claim (the passport among them), its
    // kept text, its document, its lineage.
    let before: Vec<_> = rows.iter().map(|(key, _)| key.clone()).filter(|key| is_content(key) && key.key.starts_with(&review.to_stored())).collect();
    assert!(before.len() >= 8 && before.iter().any(|key| key.table.as_str() == "calendar.source_text"), "{before:?}");
    // The kept text itself is the event's own lines of the file, byte for byte, as the large bytes of its row.
    let exact = b"SUMMARY:quarterly review\r\nDESCRIPTION:bring the figures of the quarter\r\nEND:VEVENT\r\n";
    let large = vault.large_bytes_holding(exact);
    vault.reopen();
    assert!(large.iter().any(|tables| tables.contains("calendar.source_text")), "the event's lines stand exact in the large bytes of its kept text: {large:?}");
    vault.erase_confirmed(&entity_key(review), home());
    // Tick by tick until the erase's commit; then the store is read right after that commit, before any other tick.
    let erase = (0..8).find_map(|_| vault.ticks(1).into_iter().find(|receipt| receipt.changed.contains(&entity_key(review)))).expect("the erase is committed within eight ticks");
    let missed: Vec<_> = before.iter().filter(|key| !erase.changed.contains(key)).collect();
    assert!(missed.is_empty(), "the ONE receipt of the erase names every key that stood under the event; it missed {missed:?}");
    let rows = stored(&mut vault);
    let left: Vec<_> = rows.iter().map(|(key, _)| key).filter(|key| before.contains(key)).collect();
    assert!(left.is_empty(), "right after the erase's commit none of them is stored: {left:?}");
    for table in ["memory.entity", "memory.claim", "calendar.source_text", "memory.document", "memory.lineage"] {
        assert_eq!(of_review(&rows, table), 0, "no row of {table} is left under the erased event");
    }
    vault.ticks(8);
    for words in [&b"quarterly review"[..], b"bring the figures of the quarter", REVIEW_UID.as_bytes()] {
        let left = vault.tables_holding(words);
        vault.reopen();
        assert!(left.is_empty(), "{:?} is still in {left:?}", String::from_utf8_lossy(words));
        let left = vault.large_bytes_holding(words);
        vault.reopen();
        assert!(left.is_empty(), "{:?} is still in the large bytes of {left:?}", String::from_utf8_lossy(words));
    }
    assert_eq!(read(&mut vault, offsite).summary, "team offsite", "the other event of the file stays");

    // An event found in talk names its evidence, and goes when that evidence is erased.
    let said = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "let us have lunch with the team on the ninth".into(), fields: Default::default(), source: Source::UserStated, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a turn of talk".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&said).expect("plain data"), ..Default::default() };
    let talk: core_pack_api::rows::store::RowKey = done_as(vault.owner_frame(PUT_RECORD, frame, home()));
    let record = core_pack_api::base::fingerprint::Id::from_stored(&talk.key).expect("a record's key is its id");
    let lunch = put(&mut vault, &EventPut { origin: Some(OriginSaid::Dreamer), evidence: vec![record], ..timed("lunch-0001@example.com", "lunch with the team", clock(2026, 3, 9, 12, 0), clock(2026, 3, 9, 13, 0)) });
    assert_eq!(read(&mut vault, lunch.event).origin, OriginSaid::Dreamer);
    vault.erase(&talk, home());
    let left = vault.tables_holding(b"lunch with the team");
    vault.reopen();
    assert!(left.is_empty(), "the event found in talk went with its source: {left:?}");
    let gone = vault.owner_answer(verbs::READ, &pack_calendar::forms::EventRef { event: lunch.event }, home());
    assert_eq!(refused(gone).word, words::NO_SUCH_EVENT);
}

/// Sentence 4, the owner's ruling built whole: the Owner gives a connected calendar its standing admission himself,
/// once (the import Setting at the account's row; its default is off), and from then on a pull's events come in
/// settled, with NO review and no settle of each, ONE TICK after their pull (each revision lands waiting, counted
/// as `proposed`, and the pack's own work settles it on Memory's verdict): a pull lands an event with its passport; the event absent from
/// the next whole view is cancelled with the basis "absent" and not as the organiser's cancel; seen again it is
/// live; a refused login pauses the account and cancels nothing. A file handed in beside it is no connected
/// account: what it brings still waits.
#[test]
fn through_a_test_filler_of_calendar_wire_a_pull_lands_an_event_with_its_passport_the_event_absent_from_the_next_whole_view_is_cancelled_with_the_basis_absent_seen_again_it_is_live_and_a_refused_login_pauses_the_account_and_cancels_nothing() {
    use pack_calendar::forms::{ReviewList, ReviewRef, StatusBasis, StatusSaid};
    let (mut vault, account) = opened_with_an_account();
    admit(&mut vault, account);
    let waiting = |vault: &mut proofs_host::Vault| -> ReviewList { owner(vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() }) };
    let (kept, lost) = ("kept-0001@example.com", "lost-0001@example.com");
    far_holds(&mut vault, false, &[kept, lost]);
    let first = pull_settled(&mut vault, account);
    assert_eq!((first.listed, first.fetched, first.import.landed, first.import.proposed, first.paused), (2, 2, 2, 2, false), "{first:?}");
    let landed = read(&mut vault, event_of(lost));
    assert_eq!((landed.summary.as_str(), landed.origin, landed.status, landed.proposed), ("event lost-0001@example.com", OriginSaid::Imported, StatusSaid::Confirmed, false), "the event stands as the calendar says it, with nothing waiting: {landed:?}");
    let passport = &landed.passports[0];
    assert!(landed.passports.len() == 1 && passport.system == TEAM && passport.uid == lost && passport.present && passport.admitted && !passport.outbound, "the event landed with its passport, admitted: {landed:?}");
    assert!(waiting(&mut vault).events.is_empty(), "nothing waits for a review");
    assert_eq!(pull_settled(&mut vault, account).import.unchanged, 2, "the same view again writes nothing");

    // The next whole view no longer carries it: ended here on the basis "absent", not as the organiser's cancel.
    far_holds(&mut vault, false, &[kept]);
    let second = pull_settled(&mut vault, account);
    assert_eq!((second.import.cancelled, second.import.unchanged, second.import.proposed), (1, 1, 1), "{second:?}");
    let absent = read(&mut vault, event_of(lost));
    assert_eq!((absent.status, absent.status_basis, absent.proposed), (StatusSaid::Cancelled, Some(StatusBasis::ImportedAbsence), false));
    assert!(absent.passports.len() == 1 && !absent.passports[0].present && absent.passports[0].admitted, "its passport says the system no longer carries it: {absent:?}");
    assert_eq!(read(&mut vault, event_of(kept)).status, StatusSaid::Confirmed);

    // Seen again, it is live.
    far_holds(&mut vault, false, &[kept, lost]);
    let third = pull_settled(&mut vault, account);
    assert_eq!((third.import.updated, third.import.unchanged, third.import.proposed), (1, 1, 1), "{third:?}");
    let live = read(&mut vault, event_of(lost));
    assert_eq!((live.status, live.status_basis, live.proposed), (StatusSaid::Confirmed, None, false));
    assert!(live.passports.len() == 1 && live.passports[0].present && live.passports[0].admitted, "{live:?}");

    // A refused login pauses the account and cancels nothing: it is not read as an empty calendar.
    far_holds(&mut vault, true, &[]);
    let refused_login = pull_settled(&mut vault, account);
    assert!(refused_login.paused && refused_login.import == Default::default(), "{refused_login:?}");
    for uid in [kept, lost] {
        assert_eq!(read(&mut vault, event_of(uid)).status, StatusSaid::Confirmed, "{uid} is not cancelled");
    }
    assert!(waiting(&mut vault).events.is_empty(), "no pull left anything for a review");

    // A file is no connected account: nobody admitted its source, and what it brings waits for the review.
    let handed_in = import(&mut vault, team_file(0, "quarterly review"), false);
    assert_eq!((handed_in.landed, handed_in.proposed), (2, 2), "{handed_in:?}");
    assert!(read(&mut vault, event_of(REVIEW_UID)).proposed);
}

/// An account the Owner did NOT admit (the import Setting's default is off): what a pull brings is stated as an
/// import and waits, and each step of sentence 4 stands only after the Owner's settle of the list.
#[test]
fn with_no_admission_of_its_account_what_a_pull_brings_waits_and_each_step_stands_after_the_owners_settle_of_the_list() {
    use pack_calendar::forms::{StatusBasis, StatusSaid};
    let (mut vault, account) = opened_with_an_account();
    let (kept, lost) = ("kept-0001@example.com", "lost-0001@example.com");
    far_holds(&mut vault, false, &[kept, lost]);
    let first = pull(&mut vault, account);
    assert_eq!((first.listed, first.fetched, first.import.landed, first.paused), (2, 2, 2, false), "{first:?}");
    settle_system(&mut vault, TEAM);
    let landed = read(&mut vault, event_of(lost));
    assert_eq!((landed.summary.as_str(), landed.origin, landed.status), ("event lost-0001@example.com", OriginSaid::Imported, StatusSaid::Confirmed));
    let passport = &landed.passports[0];
    assert!(landed.passports.len() == 1 && passport.system == TEAM && passport.uid == lost && passport.present && passport.admitted && !passport.outbound, "the event landed with its passport: {landed:?}");

    // The next whole view no longer carries it: ended here on the basis "absent", not as the organiser's cancel.
    far_holds(&mut vault, false, &[kept]);
    let second = pull(&mut vault, account);
    assert_eq!((second.import.cancelled, second.import.unchanged), (1, 1), "{second:?}");
    settle_system(&mut vault, TEAM);
    let absent = read(&mut vault, event_of(lost));
    assert_eq!((absent.status, absent.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedAbsence)));
    assert!(absent.passports.len() == 1 && !absent.passports[0].present, "its passport says the system no longer carries it: {absent:?}");
    assert_eq!(read(&mut vault, event_of(kept)).status, StatusSaid::Confirmed);

    // Seen again, it is live.
    far_holds(&mut vault, false, &[kept, lost]);
    let third = pull(&mut vault, account);
    assert_eq!((third.import.updated, third.import.unchanged), (1, 1), "{third:?}");
    settle_system(&mut vault, TEAM);
    let live = read(&mut vault, event_of(lost));
    assert_eq!((live.status, live.status_basis), (StatusSaid::Confirmed, None));
    assert!(live.passports.len() == 1 && live.passports[0].present);

    // A refused login pauses the account and cancels nothing: it is not read as an empty calendar.
    far_holds(&mut vault, true, &[]);
    let refused_login = pull(&mut vault, account);
    assert!(refused_login.paused && refused_login.import == Default::default(), "{refused_login:?}");
    assert_eq!(settle_system(&mut vault, TEAM).events, 0, "nothing waits: the refused pull proposed nothing");
    for uid in [kept, lost] {
        assert_eq!(read(&mut vault, event_of(uid)).status, StatusSaid::Confirmed, "{uid} is not cancelled");
    }
    let rows: Vec<pack_calendar::forms::AccountRow> = stored(&mut vault).into_iter().filter(|(key, _)| key.table == kinds::ACCOUNT).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert!(rows.len() == 1 && rows[0].paused && rows[0].paused_by == Some(words::LOGIN_REFUSED), "the account is paused and says why: {rows:?}");
}

/// Sentence 9, the part this build reaches. Data with no copy: a cancel is a claim and the row stays. A secret
/// leaving: no row of the pack holds a login or a feed's link (an account's row names its connector, its system
/// and its calendar; the login is the connector's). Money leaving and the owner locked out: not reached, since
/// nothing of this build sends.
#[test]
fn the_losses_a_cancel_is_a_claim_and_the_row_stays_and_no_row_of_the_pack_holds_a_login() {
    use pack_calendar::forms::{EventPutOutput, EventRef, StatusBasis, StatusSaid};
    let (mut vault, _account) = opened_with_an_account();
    let event = put(&mut vault, &standup()).event;
    let (events, claims) = (stored_events(&mut vault), stored_claims(&mut vault));
    let cancelled: EventPutOutput = owner(&mut vault, verbs::EVENT_CANCEL, &EventRef { event });
    assert_eq!((cancelled.event, cancelled.revision), (event, 2));
    assert_eq!((stored_events(&mut vault), stored_claims(&mut vault)), (events, claims + 1), "the cancel added one claim and took no row away");
    let seen = read(&mut vault, event);
    assert_eq!((seen.status, seen.status_basis, seen.rrule.as_deref(), seen.summary.as_str()), (StatusSaid::Cancelled, Some(StatusBasis::Owner), Some(WEEKLY_ON_MONDAY), "weekly stand-up"), "everything else of the event stands");
    assert!(occurrences(&mut vault, BERLIN).items.is_empty() && busy(&mut vault, BERLIN).spans.is_empty(), "a cancelled event blocks no time");
    // A put writes it confirmed again: the cancel is closed and kept as history.
    put(&mut vault, &standup());
    assert_eq!((read(&mut vault, event).status, occurrences(&mut vault, BERLIN).items.len()), (StatusSaid::Confirmed, 5));
    // The account's row is the pack's only row about a service: its form has no field for a login or a link.
    let accounts: Vec<pack_calendar::forms::AccountRow> = stored(&mut vault).into_iter().filter(|(key, _)| key.table == kinds::ACCOUNT).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    assert_eq!(accounts.len(), 1);
    assert_eq!((accounts[0].connector.as_str(), accounts[0].system.as_str(), accounts[0].calendar.as_str()), ("caldavstandin", TEAM, "/calendars/team-0001/"));
}

/// The budget of a window read (the lead's ruling: a dense series is answered with a cursor, not refused): a series
/// that steps by the second, beside a plain one, ends the page where its step budget ended; the page holds what
/// was walked, its cursor names the next instant, and the resumed page repeats nothing. The same in busy.
#[test]
fn a_dense_series_beside_a_plain_one_ends_a_page_at_its_step_budget_with_a_cursor_and_the_resumed_page_repeats_nothing() {
    use pack_calendar::forms::{Busy, BusyQuery, Occurrences, OccurrencesQuery};
    let mut vault = opened();
    let plain = put(&mut vault, &standup()).event;
    // The rule reads as a rule, so the put takes it: the budget is the read's.
    let dense = put(&mut vault, &EventPut { rrule: Some("FREQ=SECONDLY".into()), ..timed("every-second-0001@example.com", "a tick", clock(2026, 3, 2, 9, 0), clock(2026, 3, 2, 9, 0)) });
    assert!(dense.created);
    let ask = |vault: &mut proofs_host::Vault, cursor: Option<Vec<u8>>| -> Occurrences { owner(vault, verbs::OCCURRENCES, &OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor }) };
    let first = ask(&mut vault, None);
    let cursor = first.next.clone().expect("the page ends at the dense series' budget and says where the next starts");
    let cut = u64::from_be_bytes(cursor[..8].try_into().expect("a cursor begins with the next page's first second"));
    assert!(cut > MARCH.0 && cut < MARCH.0 + 35 * 86_400, "inside the first slice: {cut}");
    assert!(first.items.iter().any(|item| item.event == plain && item.start.utc == 1_772_438_400), "the plain series' first stand-up is on the first page");
    assert!(first.items.len() > 1_000 && first.items.iter().all(|item| item.start.utc < cut), "what was walked, and nothing past the cut");
    let second = ask(&mut vault, Some(cursor.clone()));
    assert!(!second.items.is_empty() && second.items.iter().all(|item| item.start.utc >= cut), "the resumed page repeats nothing");
    assert!(second.next.is_some(), "and ends at its own budget");
    // A read that names the plain event alone is not cut by the dense one.
    let alone: Occurrences = owner(&mut vault, verbs::OCCURRENCES, &OccurrencesQuery { event: Some(plain), from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor: None });
    assert_eq!((alone.items.len(), alone.next), (5, None));
    let busy = |vault: &mut proofs_host::Vault, cursor: Option<Vec<u8>>| -> Busy { owner(vault, verbs::BUSY, &BusyQuery { from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), accounts: Vec::new(), cursor }) };
    let busy_first = busy(&mut vault, None);
    assert_eq!(busy_first.next, Some(cursor.clone()), "busy ends its page at the same instant");
    assert!(!busy_first.spans.is_empty() && busy_first.spans.iter().all(|span| span.end.utc < cut), "{:?}", busy_first.spans);
    let busy_second = busy(&mut vault, Some(cursor));
    assert!(busy_second.spans.iter().all(|span| span.start.utc >= cut), "the resumed page of busy repeats nothing");
}
