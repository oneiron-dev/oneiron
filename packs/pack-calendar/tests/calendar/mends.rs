//! The doors of the mends after the second reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use pack_calendar::forms::{AccountArgs, AccountRef, AttendeeSaid, Busy, BusyQuery, EventPut, EventRef, ImportAnswer, ImportArgs, ImportOutput, PullOutput, StatusSaid, TimeKindSaid};
use pack_calendar::{kinds, verbs, words};
use proofs_host::refused;

const KEPT: &str = "kept-0001@example.com";
const LOST: &str = "lost-0001@example.com";

/// A file is a source of its own namespace and never a whole view: it asserts no attached account's system and
/// ends none of the account's events by absence.
#[test]
fn a_file_handed_in_stands_under_its_own_source_and_says_no_whole_view_so_it_ends_nothing_of_an_attached_account() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let empty = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//rules//EN\r\nEND:VCALENDAR\r\n".to_vec();
    let whole = vault.owner_answer(verbs::IMPORT, &ImportArgs { system: TEAM.to_owned(), text: empty, whole_view: true }, home());
    assert_eq!(refused(whole).word, words::BAD_VALUE, "a file says no whole view of a calendar");
    assert_eq!(read(&mut vault, event_of(KEPT)).status, StatusSaid::Confirmed);
    // The same event in a file that names the account's system: its passport stands under the file's own source.
    let text = resource(KEPT, "the event as a file says it", "20260312T090000Z", "20260312T100000Z");
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: TEAM.to_owned(), text, whole_view: false });
    let seen = read(&mut vault, event_of(KEPT));
    let mut passports: Vec<(&str, bool)> = seen.passports.iter().map(|passport| (passport.system.as_str(), passport.admitted)).collect();
    passports.sort_unstable();
    assert_eq!(passports, vec![(TEAM, true), ("file:caldav:team-0001", false)], "{seen:?}");
    assert_eq!(pull(&mut vault, account).import.unchanged, 1, "the account's own passport was not touched by the file");
}

/// The admitted head classifies a revision; the one that waits tells only its own replay (old
/// `passport/feed_diff.rs`): with 1 admitted and 3 waiting, 3 again writes nothing and 2 takes the place of 3.
#[test]
fn the_admitted_head_classifies_a_revision_and_the_revision_that_waits_tells_only_its_own_replay() {
    let mut vault = opened();
    import(&mut vault, team_file(1, "the first"), false);
    settle(&mut vault, true);
    let third = import(&mut vault, team_file(3, "the third"), false);
    assert_eq!((third.updated, third.unchanged), (1, 1), "{third:?}");
    let before = stored_content(&mut vault);
    let replay = import(&mut vault, team_file(3, "the third"), false);
    assert_eq!((replay.updated, replay.unchanged), (0, 2), "the revision that waits, sent again, writes nothing: {replay:?}");
    assert_eq!(stored_content(&mut vault), before);
    let second = import(&mut vault, team_file(2, "the second"), false);
    assert_eq!((second.updated, second.unchanged), (1, 1), "2 is newer than the admitted 1: {second:?}");
    let seen = read(&mut vault, event_of(REVIEW_UID));
    let mut revisions: Vec<(u32, bool)> = seen.passports.iter().map(|passport| (passport.revision, passport.admitted)).collect();
    revisions.sort_unstable();
    assert_eq!((revisions, seen.summary.as_str()), (vec![(1, true), (2, false)], "the first"), "2 waits in the place of 3, and the event stands as 1 set it");
    settle(&mut vault, true);
    let settled = read(&mut vault, event_of(REVIEW_UID));
    assert_eq!((settled.summary.as_str(), settled.passports.len(), settled.passports[0].revision, settled.proposed), ("the second", 1, 2, false));
}

/// An absence that still waits is closed when the next pull carries the event again as its admitted revision
/// says it: nothing else moves, and nothing is left for a review.
#[test]
fn an_absence_that_still_waits_is_closed_when_the_next_pull_carries_the_event_again() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT, LOST]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    far_holds(&mut vault, false, &[KEPT]);
    assert_eq!(pull(&mut vault, account).import.cancelled, 1);
    far_holds(&mut vault, false, &[KEPT, LOST]);
    let third = pull(&mut vault, account);
    assert_eq!((third.import.restored, third.import.unchanged, third.import.updated), (1, 1, 0), "{third:?}");
    let live = read(&mut vault, event_of(LOST));
    assert!(!live.proposed && live.status == StatusSaid::Confirmed && live.passports.len() == 1 && live.passports[0].present && live.passports[0].admitted, "{live:?}");
    assert_eq!(settle_system(&mut vault, TEAM).events, 0, "nothing waits");
}

fn account_rows(vault: &mut proofs_host::Vault) -> Vec<pack_calendar::forms::AccountRow> {
    stored(vault).into_iter().filter(|(key, _)| key.table == kinds::ACCOUNT).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// An account is named by the connector's opaque id: a link, a login in the name, the spelling of a handle of
/// custody and a file's namespace are refused, and no row keeps them.
#[test]
fn an_account_is_named_by_an_opaque_id_and_a_link_a_login_a_handles_spelling_and_a_files_source_are_refused() {
    let (mut vault, _account) = opened_with_an_account();
    let named = |system: &str, calendar: &str| AccountArgs { connector: crate::wire_filler::FILLER, system: system.to_owned(), calendar: calendar.to_owned(), read_only: true };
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
    // A calendar id shaped like an address is an opaque id and is taken.
    let taken: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &named("caldav:group-0001", "group-0001@group.calendar.example.com"));
    assert!(taken.attached);
}

/// A pull runs at the account's own place: from the place above it is refused and lands nothing; at its place it
/// lands the events there.
#[test]
fn a_pull_runs_at_the_accounts_own_place_and_from_the_place_above_it_is_refused_and_lands_nothing() {
    let (mut vault, _home_account) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let args = AccountArgs { connector: crate::wire_filler::FILLER, system: "caldav:project-0001".to_owned(), calendar: "/calendars/project-0001/".to_owned(), read_only: true };
    let attached: pack_calendar::forms::AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_ATTACH, &args, project));
    let resources = vec![("/calendars/project-0001/a.ics".to_owned(), "\"etag-a\"".to_owned(), resource(KEPT, "an event of the project", "20260312T090000Z", "20260312T100000Z"))];
    let _: crate::wire_filler::Far = done_as(vault.owner_answer(crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources }, project));
    let from_above = vault.owner_answer(verbs::PULL, &AccountRef { account: attached.account }, home());
    assert_eq!(refused(from_above).word, words::ACCOUNT_ELSEWHERE);
    assert_eq!(stored_events(&mut vault), 0, "the refused pull landed nothing");
    let at_its_place: PullOutput = done_as(vault.owner_answer(verbs::PULL, &AccountRef { account: attached.account }, project));
    assert_eq!(at_its_place.import.landed, 1, "{at_its_place:?}");
    let places: Vec<_> = stored(&mut vault).into_iter().filter(|(_, row)| row.kind == kinds::EVENT).map(|(_, row)| row.place).collect();
    assert_eq!(places, vec![project], "the event stands at the account's place");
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

/// The calendars a busy read names are chosen before any expansion and any ceiling: a dense series of a calendar
/// that was not asked for does not refuse the answer.
#[test]
fn busy_for_a_named_calendar_is_not_refused_by_a_dense_series_of_a_calendar_that_was_not_asked_for() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    put(&mut vault, &EventPut { rrule: Some("FREQ=SECONDLY".into()), ..timed("every-second-0001@example.com", "a tick", clock(2026, 3, 2, 9, 0), clock(2026, 3, 2, 9, 0)) });
    let named: Busy = owner(&mut vault, verbs::BUSY, &BusyQuery { from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), accounts: vec![account], cursor: None });
    assert_eq!(named.spans.iter().map(|span| (span.start.utc, span.end.utc)).collect::<Vec<_>>(), vec![(1_773_306_000, 1_773_309_599)], "the named calendar's hour on 12 March");
}

/// Every interval of a page is cut to that page: a lone floating event given on the first page is not given
/// again on the page after it.
#[test]
fn a_resumed_page_of_busy_repeats_nothing_of_a_lone_floating_event_given_on_the_page_before() {
    let mut vault = opened();
    put(&mut vault, &EventPut { time_kind: TimeKindSaid::Floating, zone: None, ..timed("floating-0001@example.com", "a floating hour", clock(2026, 3, 4, 10, 0), clock(2026, 3, 4, 11, 0)) });
    let page = |vault: &mut proofs_host::Vault, cursor: Option<Vec<u8>>| -> Busy { owner(vault, verbs::BUSY, &BusyQuery { from_utc: MARCH.0, to_utc: MARCH.0 + 3 * 365 * 86_400, zone: BERLIN.into(), accounts: Vec::new(), cursor }) };
    let first = page(&mut vault, None);
    assert!(first.spans.len() == 1 && first.next.is_some(), "{first:?}");
    let second = page(&mut vault, first.next.clone());
    assert!(second.spans.is_empty(), "the second page repeats nothing: {second:?}");
}

/// An attendee's role and status are a vendor's words: a separator inside one shifts no field.
#[test]
fn an_attendees_role_and_status_with_a_separator_inside_read_back_as_they_were_said() {
    let mut vault = opened();
    let guest = AttendeeSaid { who: "mailto:guest-0001@example.com".into(), role: "CHAIR;X-STAND-IN".into(), partstat: "NEEDS-ACTION;7:x".into() };
    let event = put(&mut vault, &EventPut { attendees: vec![guest.clone()], ..timed("guests-0001@example.com", "with a guest", clock(2026, 3, 4, 10, 0), clock(2026, 3, 4, 11, 0)) }).event;
    assert_eq!(read(&mut vault, event).attendees, vec![guest]);
}
