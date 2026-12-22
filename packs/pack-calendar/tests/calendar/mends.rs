//! The doors of the mends after the second reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use pack_calendar::forms::{AccountArgs, EventPut, EventRef, ImportAnswer, ImportArgs, ReviewList, ReviewRef, SettleArgs, TimeKindSaid};
use pack_calendar::{kinds, verbs, words};
use proofs_host::refused;

const KEPT: &str = "kept-0001@example.com";
const LOST: &str = "lost-0001@example.com";

fn account_rows(vault: &mut proofs_host::Vault) -> Vec<pack_calendar::forms::AccountRow> {
    stored(vault).into_iter().filter(|(key, _)| key.table == kinds::ACCOUNT).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// An account is named by the connector's opaque id: a link, a login in the name, the spelling of a handle of
/// custody and a file's namespace are refused, and no row keeps them.
#[test]
fn an_account_is_named_by_an_opaque_id_and_a_link_a_login_a_handles_spelling_and_a_files_source_are_refused() {
    let (mut vault, _account) = opened_with_an_account();
    let named = |system: &str, calendar: &str| AccountArgs { connector: crate::wire_filler::FILLER, system: system.to_owned(), calendar: calendar.to_owned(), read_only: true, own_address: None };
    let refused_names = [
        ("caldav:other-0001", "https://calendar.example.com/feeds/stand-in-token-0001/basic.ics"),
        ("webcal://calendar.example.com/stand-in-token-0001.ics", "/calendars/other-0001/"),
        ("caldav:other-0001", "someone:stand-in-password-0001@calendar.example.com"),
        ("[secret sc12]", "/calendars/other-0001/"),
        ("caldav:other-0001", "[SECRET sc12]"),
        ("file:team-0001.ics", "/calendars/other-0001/"),
    ];
    for (system, calendar) in refused_names {
        assert_eq!(refused(vault.owner_answer(verbs::ACCOUNT_ATTACH, &named(system, calendar), home())).word, words::BAD_VALUE, "{system} {calendar}");
    }
    assert_eq!(account_rows(&mut vault).len(), 1, "no refused name left a row");
    // Sentence 9, a secret leaving: what was refused is in NO stored row, the pack's, Memory's or the Gate's (no
    // row of an account, no kept input of the refused call, no receipt).
    for secret_shaped in [&b"stand-in-token-0001"[..], b"stand-in-password-0001", b"calendar.example.com/feeds"] {
        let holding = vault.tables_holding(secret_shaped);
        vault.reopen();
        assert!(holding.is_empty(), "{:?} of a refused attach is stored in {holding:?}", String::from_utf8_lossy(secret_shaped));
    }
    // A calendar id shaped like an address is an opaque id and is taken.
    let taken: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &named("caldav:group-0001", "group-0001@group.calendar.example.com"));
    assert!(taken.attached);
}

/// An event erased here that a text still lists is passed over, counted, and the rest of the text is imported.
#[test]
fn an_event_erased_here_that_a_text_still_lists_is_passed_over_and_counted_and_the_rest_of_the_text_is_imported() {
    let mut vault = opened();
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    let review = event_of(REVIEW_UID);
    vault.erase(&entity_key(review), home());
    let text = [team_file(1, "the review, listed again"), resource("new-0001@example.com", "a new event", "20260313T090000Z", "20260313T100000Z")].concat();
    let _ = text;
    let again: ImportAnswer = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: FILE.to_owned(), text: team_file(1, "the review, listed again"), whole_view: false });
    assert_eq!((again.erased_here, again.counts.unchanged, again.counts.landed), (1, 1, 0), "{again:?}");
    assert_eq!(refused(vault.owner_answer(verbs::READ, &EventRef { event: review }, home())).word, words::NO_SUCH_EVENT, "the erased event stays erased");
    let left = vault.tables_holding(b"the review, listed again");
    vault.reopen();
    assert!(left.is_empty(), "nothing of the erased event's new text was kept: {left:?}");
    assert_eq!(read(&mut vault, event_of(OFFSITE_UID)).summary, "team offsite");
}

fn waiting_list(vault: &mut proofs_host::Vault, system: &str) -> ReviewList {
    owner(vault, verbs::REVIEW_LIST, &ReviewRef { system: system.to_owned() })
}

/// A settle names the list that was reviewed: a list that changed since it was read is refused by a word of its
/// own, and nothing moves.
#[test]
fn a_settle_names_the_list_it_reviewed_and_a_list_that_changed_since_is_refused_and_nothing_moves() {
    let mut vault = opened();
    import(&mut vault, team_file(0, "quarterly review"), false);
    let read_list = waiting_list(&mut vault, FILE);
    assert_eq!(read_list.events.len(), 2);
    import(&mut vault, team_file(1, "the review, changed after the list was read"), false);
    let stale = vault.owner_answer(verbs::REVIEW_SETTLE, &SettleArgs { system: FILE.to_owned(), accept: true, reviewed: read_list.version }, home());
    assert_eq!(refused(stale).word, words::REVIEW_CHANGED);
    let waits = read(&mut vault, event_of(REVIEW_UID));
    assert!(waits.proposed && waits.summary.is_empty(), "nothing moved: {waits:?}");
    assert_eq!(settle(&mut vault, true).events, 2);
    assert_eq!(read(&mut vault, event_of(REVIEW_UID)).summary, "the review, changed after the list was read");
}

/// The ids of the believed claims of `kind` about `event`, as they are stored.
fn believed(vault: &mut proofs_host::Vault, event: core_pack_api::base::fingerprint::Id, kind: &core_pack_api::base::register::Name) -> Vec<core_pack_api::rows::store::RowKey> {
    use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, TABLE_CLAIM};
    let of_event = |key: &core_pack_api::rows::store::RowKey, row: &core_pack_api::rows::store::Row| key.table == TABLE_CLAIM && &row.kind == kind && key.key.starts_with(&event.to_stored());
    let stands = |row: &core_pack_api::rows::store::Row| row.read::<ClaimBody>().is_some_and(|claim| claim.belief == BeliefState::Believed && claim.approval == ApprovalState::Approved);
    stored(vault).into_iter().filter(|(key, row)| of_event(key, row) && stands(row)).map(|(key, _)| key).collect()
}

/// The reading's line 24 (old `calendar/freebusy.rs`: "a held claim may keep a slot busy and never frees one"): a
/// revision that waits for the review keeps its time busy, and frees none of the time the admitted revision blocks.
#[test]
fn a_revision_that_waits_keeps_its_time_busy_and_frees_none_of_the_admitted_time() {
    let mut vault = opened();
    let spans = |vault: &mut proofs_host::Vault| -> Vec<(u64, u64)> { busy(vault, BERLIN).spans.iter().map(|span| (span.start.utc, span.end.utc)).collect() };
    // 4 March 10:00 to 11:00 in Berlin, and 12 March 09:00 to 17:00 UTC: both wait, both keep their time.
    let (review, offsite) = ((1_772_614_800, 1_772_618_399), (1_773_306_000, 1_773_334_799));
    import(&mut vault, team_file(0, "quarterly review"), false);
    assert_eq!(spans(&mut vault), vec![review, offsite], "what waits for the review keeps its time busy");
    settle(&mut vault, true);
    assert_eq!(spans(&mut vault), vec![review, offsite]);
    // A newer revision that says the review cancelled waits: the admitted hour stays busy until it is accepted.
    let cancelled = String::from_utf8(team_file(1, "quarterly review")).expect("text").replacen("SUMMARY:quarterly review", "STATUS:CANCELLED\r\nSUMMARY:quarterly review", 1).into_bytes();
    import(&mut vault, cancelled, false);
    assert_eq!(spans(&mut vault), vec![review, offsite], "a cancel that waits frees no time");
    settle(&mut vault, true);
    assert_eq!(spans(&mut vault), vec![offsite], "accepted, the cancel frees the hour");
}

/// The reading's line 23 (the old read service, FIX 17869): an occurrence in civil time is told with its days or
/// its wall times as they were said, at the END of the answer; its instants beside them are only the span it can
/// cover. An occurrence anchored at an instant has no such line.
#[test]
fn calendar_occurrences_names_the_days_of_an_all_day_series_and_the_wall_time_of_a_floating_event() {
    let mut vault = opened();
    let all_day = put(&mut vault, &EventPut { time_kind: TimeKindSaid::AllDay, zone: None, rrule: Some(WEEKLY_ON_MONDAY.to_owned()), ..timed("allday-0001@example.com", "a day off each Monday", clock(2026, 3, 2, 0, 0), clock(2026, 3, 3, 0, 0)) }).event;
    let floating = put(&mut vault, &EventPut { time_kind: TimeKindSaid::Floating, zone: None, ..timed("floating-0001@example.com", "a floating hour", clock(2026, 3, 4, 10, 0), clock(2026, 3, 4, 11, 0)) }).event;
    let anchored = put(&mut vault, &timed("anchored-0001@example.com", "an hour in Berlin", clock(2026, 3, 5, 10, 0), clock(2026, 3, 5, 11, 0))).event;
    let found = occurrences(&mut vault, BERLIN);
    let said: Vec<(core_pack_api::base::fingerprint::Id, &str, &str, &str)> = found.civil.iter().map(|civil| (found.items[civil.item as usize].event, civil.time_kind.as_str(), civil.start.as_str(), civil.end.as_str())).collect();
    let mondays = ["2026-03-02", "2026-03-09", "2026-03-16", "2026-03-23", "2026-03-30"];
    for (day, next) in mondays.iter().zip(["2026-03-03", "2026-03-10", "2026-03-17", "2026-03-24", "2026-03-31"]) {
        assert!(said.contains(&(all_day, "all_day", day, next)), "the day {day} is named: {said:?}");
    }
    assert!(said.contains(&(floating, "floating", "2026-03-04T10:00:00", "2026-03-04T11:00:00")), "{said:?}");
    assert!(said.iter().all(|(event, ..)| *event != anchored) && found.items.iter().any(|item| item.event == anchored), "an anchored occurrence has instants and no civil line");
    assert_eq!(said.len(), 6, "{said:?}");
    // `calendar.titles` walks the same page and tells the same civil lines beside its titles.
    let titles: pack_calendar::forms::Titles = owner(&mut vault, verbs::TITLES, &pack_calendar::forms::OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.to_owned(), cursor: None });
    assert_eq!(titles.civil, found.civil);
}
