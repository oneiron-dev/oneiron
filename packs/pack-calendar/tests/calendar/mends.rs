//! The doors of the mends after the second reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use pack_calendar::forms::{AccountArgs, AccountRef, AttendeeSaid, Busy, BusyQuery, EventPut, EventRef, ImportAnswer, ImportArgs, ImportOutput, OriginSaid, PullOutput, ReviewList, ReviewRef, SettleArgs, StatusSaid, TimeKindSaid};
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

/// A pull runs at the account's own place: from the place above it is refused and lands nothing; at its place it
/// lands the events there.
#[test]
fn a_pull_runs_at_the_accounts_own_place_and_from_the_place_above_it_is_refused_and_lands_nothing() {
    let (mut vault, _home_account) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let args = AccountArgs { connector: crate::wire_filler::FILLER, system: "caldav:project-0001".to_owned(), calendar: "/calendars/project-0001/".to_owned(), read_only: true, own_address: None };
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

fn waiting_list(vault: &mut proofs_host::Vault, system: &str) -> ReviewList {
    owner(vault, verbs::REVIEW_LIST, &ReviewRef { system: system.to_owned() })
}

/// Every waiting claim, text and passport belongs to one source: two sources on one UID wait apart, a pull of one
/// changes nothing of the other, and a settle of one answers for its own list alone.
#[test]
fn two_sources_on_one_uid_wait_apart_and_a_pull_or_a_settle_of_one_touches_no_claim_text_or_passport_of_the_other() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    let file = "file:other-0001.ics";
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: file.to_owned(), text: resource(KEPT, "the event as the file says it", "20260312T110000Z", "20260312T120000Z"), whole_view: false });
    let both = read(&mut vault, event_of(KEPT));
    assert!(both.passports.len() == 2 && both.passports.iter().all(|passport| !passport.admitted), "{both:?}");
    let of_file = waiting_list(&mut vault, file);
    assert_eq!(of_file.events, vec![event_of(KEPT)]);
    // The calendar says the event anew: its own waiting revision is replaced, and the file's stands as it was.
    let resources = vec![("/calendars/team-0001/kept.ics".to_owned(), "\"etag-2\"".to_owned(), resource(KEPT, "the event as the calendar says it now", "20260312T140000Z", "20260312T150000Z"))];
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources });
    assert_eq!(pull(&mut vault, account).import.updated, 1);
    assert_eq!(waiting_list(&mut vault, file), of_file, "a pull of the account changed nothing of the file's waiting revision");
    // The Owner declines the calendar's list: the file's still waits whole, with its text.
    assert_eq!(settle_as(&mut vault, TEAM, false).events, 1);
    assert_eq!(waiting_list(&mut vault, file), of_file, "a settle of the account touched no claim of the file");
    let left = read(&mut vault, event_of(KEPT));
    assert_eq!(left.passports.iter().map(|passport| (passport.system.as_str(), passport.admitted)).collect::<Vec<_>>(), vec![(file, false)], "{left:?}");
    let gone = vault.tables_holding(b"the event as the calendar says it now");
    vault.reopen();
    // (The stand-in of the far calendar holds them still, and the call that set it: neither is the pack's.)
    assert!(gone.iter().all(|table| !table.starts_with("calendar.") && !table.starts_with("memory.")), "the declined revision's words are in no row of the pack's and none of Memory's: {gone:?}");
    // The file's list is accepted: the event stands as the file says it, with the file's words.
    assert_eq!(settle_as(&mut vault, file, true).events, 1);
    let stands = read(&mut vault, event_of(KEPT));
    assert_eq!((stands.summary.as_str(), stands.span_utc, stands.origin, stands.proposed), ("the event as the file says it", Some((1_773_313_200, 1_773_316_799)), OriginSaid::Imported, false), "{stands:?}");
    assert!(stands.passports.len() == 1 && stands.passports[0].admitted && stands.passports[0].system == file);
}

/// The text of a revision that waits is kept apart from the admitted revision's: declined, only its own copy goes.
#[test]
fn a_declined_revision_of_an_admitted_event_takes_only_its_own_text_and_the_admitted_text_stays() {
    let mut vault = opened();
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    import(&mut vault, team_file(1, "the review, moved"), false);
    let kept = |vault: &mut proofs_host::Vault, words: &[u8]| -> usize {
        let holding = vault.tables_holding(words);
        vault.reopen();
        holding.iter().filter(|table| table.starts_with("calendar.source_text")).count()
    };
    assert_eq!((kept(&mut vault, b"quarterly review"), kept(&mut vault, b"the review, moved")), (1, 1), "the admitted text and the waiting text stand apart");
    settle(&mut vault, false);
    assert_eq!((kept(&mut vault, b"quarterly review"), kept(&mut vault, b"the review, moved")), (1, 0), "the declined copy alone is gone");
    let stands = read(&mut vault, event_of(REVIEW_UID));
    assert_eq!((stands.summary.as_str(), stands.proposed, stands.passports.len(), stands.passports[0].revision, stands.passports[0].admitted), ("quarterly review", false, 1, 0, true));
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

/// What `meetings` reads at the end of `calendar.read`'s answer: for each attendee whether they are outside the
/// vault (an Owner by id and the attached account's own address are the vault's own), and the moment the status
/// was said.
#[test]
fn calendar_read_tells_for_each_attendee_whether_they_are_outside_the_vault_and_the_moment_the_status_was_said() {
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = proofs_host::Vault::open(proofs_host::Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&pack_calendar::declaration());
    vault.install(&filler_declaration);
    let _: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { connector: crate::wire_filler::FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: Some("mailto:team-0001@example.com".to_owned()) });
    // The account's row is reached by no erase: it keeps a mark of its person's address, never the address.
    let holding: Vec<String> = vault.tables_holding(b"team-0001@example.com").into_iter().filter(|table| table.starts_with("calendar.")).collect();
    vault.reopen();
    assert!(holding.is_empty(), "the address its person is invited by stands in no row of the pack's: {holding:?}");
    let owner_id = vault.owner_person().0.to_hex();
    let said = |who: &str| AttendeeSaid { who: who.to_owned(), role: "REQ-PARTICIPANT".into(), partstat: "NEEDS-ACTION".into() };
    let attendees = vec![said("MAILTO:Team-0001@example.com"), said("mailto:guest-0001@example.com"), said(&owner_id), said("guest-0002@example.com")];
    let event = put(&mut vault, &EventPut { attendees: attendees.clone(), ..timed("guests-0002@example.com", "with guests", clock(2026, 3, 4, 10, 0), clock(2026, 3, 4, 11, 0)) }).event;
    let seen = read(&mut vault, event);
    let outside: Vec<(&str, bool)> = seen.attendees.iter().map(|attendee| attendee.who.as_str()).zip(seen.attendee_outside.iter().copied()).collect();
    let mut expected = vec![("MAILTO:Team-0001@example.com", false), ("mailto:guest-0001@example.com", true), (owner_id.as_str(), false), ("guest-0002@example.com", true)];
    let mut outside_sorted = outside.clone();
    outside_sorted.sort_unstable();
    expected.sort_unstable();
    assert_eq!(outside_sorted, expected, "{seen:?}");
    assert_eq!(seen.status_said_at, None, "no status was said of an event as it was made");
    let _: pack_calendar::forms::EventPutOutput = owner(&mut vault, verbs::EVENT_CANCEL, &EventRef { event });
    let cancelled = read(&mut vault, event);
    assert!(cancelled.status == StatusSaid::Cancelled && cancelled.status_said_at.is_some(), "the cancel's own moment, on the vault's clock: {cancelled:?}");
}

/// A claim of the pack's kinds is stated by the pack alone: the core's generic claim verb refuses a passport, the
/// Owner's too (`gate.row_of_a_packs_kind`; turned round with the core's landing of the claim door: before it the
/// verb took the claim and the pack's own check by the source class kept it from steering). The pull that follows
/// is steered by nothing.
#[test]
fn a_passport_stated_through_memorys_own_verb_is_refused_by_the_core_and_steers_no_pull() {
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use pack_calendar::claim_text::{Fact, PassportValue};
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let forged = Fact::Passport(PassportValue { system: TEAM.to_owned(), uid: KEPT.to_owned(), revision: 99, content_hash: [0; 32], outbound: false, seen_at: 1, present: true });
    let stated = StateClaimInput { kind: kinds::PASSPORT, subject: EntityId(event_of(KEPT)), predicate: kinds::PASSPORT, value: forged.text(), holds: core_pack_api::rows::scope::Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a claim stated by hand".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&stated).expect("plain data"), ..Default::default() };
    assert_eq!(refused(vault.owner_frame(STATE_CLAIM, frame, home())).word.as_str(), "gate.row_of_a_packs_kind", "the core's generic verb states no claim of the pack's kinds");
    // The calendar says the event anew, at a revision below the forged one: the pull takes it.
    let text = String::from_utf8(resource(KEPT, "the event, said anew", "20260312T140000Z", "20260312T150000Z")).expect("text").replace("DTSTAMP:", "SEQUENCE:1\r\nDTSTAMP:").into_bytes();
    let resources = vec![("/calendars/team-0001/kept.ics".to_owned(), "\"etag-2\"".to_owned(), text)];
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources });
    assert_eq!(pull(&mut vault, account).import.updated, 1, "the stated passport steered nothing");
}

/// The ids of the believed claims of `kind` about `event`, as they are stored.
fn believed(vault: &mut proofs_host::Vault, event: core_pack_api::base::fingerprint::Id, kind: &core_pack_api::base::register::Name) -> Vec<core_pack_api::rows::store::RowKey> {
    use core_pack_api::rows::memory::{ApprovalState, BeliefState, ClaimBody, TABLE_CLAIM};
    let of_event = |key: &core_pack_api::rows::store::RowKey, row: &core_pack_api::rows::store::Row| key.table == TABLE_CLAIM && &row.kind == kind && key.key.starts_with(&event.to_stored());
    let stands = |row: &core_pack_api::rows::store::Row| row.read::<ClaimBody>().is_some_and(|claim| claim.belief == BeliefState::Believed && claim.approval == ApprovalState::Approved);
    stored(vault).into_iter().filter(|(key, row)| of_event(key, row) && stands(row)).map(|(key, _)| key).collect()
}

/// The reading's line 7, for an approval (old `calendar/ingest/property_claims.rs`: a source's reconcile retracts
/// only the claims that source holds): an accepted revision closes the facts its own source's admitted revision
/// stated, and no admitted fact of another source.
#[test]
fn an_accepted_revision_closes_the_facts_its_own_source_admitted_and_no_admitted_fact_of_another_source() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let of_the_calendar = believed(&mut vault, event_of(KEPT), &kinds::TIME_KIND);
    assert_eq!(of_the_calendar.len(), 1, "the calendar's admitted revision stated the event's kind of time");
    // A file says the same event and is accepted: the calendar's admitted fact stands beside the file's.
    let file = "file:other-0001.ics";
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: file.to_owned(), text: resource(KEPT, "the event as the file says it", "20260312T110000Z", "20260312T120000Z"), whole_view: false });
    assert_eq!(settle_as(&mut vault, file, true).events, 1);
    let both = believed(&mut vault, event_of(KEPT), &kinds::TIME_KIND);
    assert!(both.len() == 2 && both.contains(&of_the_calendar[0]), "the file's approval closed no fact the calendar admitted: {both:?}");
    // The calendar says the event anew and is accepted: its own admitted fact is closed, the file's stands.
    let text = String::from_utf8(resource(KEPT, "the event, said anew", "20260312T140000Z", "20260312T150000Z")).expect("text").replace("DTSTAMP:", "SEQUENCE:1\r\nDTSTAMP:").into_bytes();
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources: vec![("/calendars/team-0001/kept.ics".to_owned(), "\"etag-2\"".to_owned(), text)] });
    assert_eq!(pull(&mut vault, account).import.updated, 1);
    assert_eq!(settle_as(&mut vault, TEAM, true).events, 1);
    let after = believed(&mut vault, event_of(KEPT), &kinds::TIME_KIND);
    let of_the_file: Vec<_> = both.iter().filter(|key| **key != of_the_calendar[0]).collect();
    assert!(after.len() == 2 && !after.contains(&of_the_calendar[0]) && after.contains(of_the_file[0]), "the calendar's newer revision closed its own fact and not the file's: {after:?}");
}

/// The same door for a passport labelled an import, and for a MEMBER who holds the generic verb's power and states
/// the pack's STATUS claim (a cancel of an event): both are refused by the core. The pack's own check stays: a
/// claim counts as the publisher's word by its source class AND by the row of the pack's own that names it. The
/// waiting revision of the calendar's is known again as itself.
#[test]
fn a_passport_labelled_an_import_and_a_members_status_claim_through_memorys_own_verb_are_refused_by_the_core() {
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use pack_calendar::claim_text::{Fact, PassportValue};
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let text = String::from_utf8(resource(KEPT, "the event, said anew", "20260312T140000Z", "20260312T150000Z")).expect("text").replace("DTSTAMP:", "SEQUENCE:1\r\nDTSTAMP:").into_bytes();
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources: vec![("/calendars/team-0001/kept.ics".to_owned(), "\"etag-2\"".to_owned(), text)] });
    assert_eq!(pull(&mut vault, account).import.updated, 1, "the calendar's newer revision waits");
    let forged = Fact::Passport(PassportValue { system: TEAM.to_owned(), uid: KEPT.to_owned(), revision: 99, content_hash: [0; 32], outbound: false, seen_at: 1, present: true });
    let stated = StateClaimInput { kind: kinds::PASSPORT, subject: EntityId(event_of(KEPT)), predicate: kinds::PASSPORT, value: forged.text(), holds: core_pack_api::rows::scope::Window::ALWAYS, source: Source::Imported, stake: Stake::Ordinary, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a claim stated by hand as an import".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&stated).expect("plain data"), ..Default::default() };
    assert_eq!(refused(vault.owner_frame(STATE_CLAIM, frame, home())).word.as_str(), "gate.row_of_a_packs_kind", "labelled an import or not, the core's verb states no passport");
    // A member who holds the generic verb's power by name states the pack's status claim: refused by the same door.
    let member = vault.let_in("a member who states claims", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[STATE_CLAIM], core_pack_api::decls::grant::Reach::At(home()));
    let cancel = Fact::Status(pack_calendar::claim_values::CalendarStatusValue { status: pack_calendar::claim_values::CalendarStatus::Cancelled, basis: pack_calendar::claim_values::CalendarStatusBasis::Owner, recorded_at: 1 });
    let stated = StateClaimInput { kind: kinds::STATUS, subject: EntityId(event_of(KEPT)), predicate: kinds::STATUS, value: cancel.text(), holds: core_pack_api::rows::scope::Window::ALWAYS, source: Source::UserStated, stake: Stake::Ordinary, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a cancel stated by hand".to_vec() };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&stated).expect("plain data"), ..Default::default() };
    let by_a_member = vault.call(Some(member.key.clone()), STATE_CLAIM, frame, home());
    assert_eq!(refused(by_a_member).word.as_str(), "gate.row_of_a_packs_kind", "a member's generic statement of the pack's status claim is refused");
    assert_eq!(read(&mut vault, event_of(KEPT)).status, StatusSaid::Confirmed, "the event is not cancelled");
    let again = pull(&mut vault, account).import;
    assert_eq!((again.unchanged, again.updated, again.proposed), (1, 0, 0), "the waiting revision is known again as itself, whatever the stated passport says");
}

/// The reading's line 21 (old `calendar/ingest/admission/recurrence.rs`, "recurrence exception has no master"): a
/// detached occurrence whose series is not here and not in the same text makes no event of its own; it is counted
/// as refused and the rest of the text is imported. With its series in the text it lands under it.
#[test]
fn a_detached_occurrence_whose_series_is_not_here_makes_no_event_and_is_counted_as_refused() {
    let mut vault = opened();
    let orphan = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//rules//EN\r\nBEGIN:VEVENT\r\nUID:series-0001@example.com\r\nRECURRENCE-ID:20260309T090000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260309T100000Z\r\nDTEND:20260309T103000Z\r\nSUMMARY:the stand-up, one hour later\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:plain-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nDTEND:20260312T100000Z\r\nSUMMARY:a plain event\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let alone = import(&mut vault, orphan.into(), false);
    assert_eq!((alone.landed, alone.refused), (1, 1), "the plain event lands, the occurrence with no series does not: {alone:?}");
    assert_eq!(stored_events(&mut vault), 1);
    let series = "BEGIN:VEVENT\r\nUID:series-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260302T090000Z\r\nDTEND:20260302T093000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:the stand-up\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let with_its_series = import(&mut vault, orphan.replace("END:VCALENDAR\r\n", series).into(), false);
    assert_eq!((with_its_series.landed, with_its_series.refused, with_its_series.unchanged), (2, 0, 1), "{with_its_series:?}");
    assert_eq!(stored_events(&mut vault), 3);
}

/// The reading's line 32: a pull that a refused login pauses says so in its receipt, by a word the pack declares,
/// also when it is the armed job's own act that nobody watches.
#[test]
fn a_pull_that_a_refused_login_pauses_ends_in_a_declared_receipt_word_also_as_the_armed_job() {
    let (mut vault, _account) = opened_with_an_account();
    far_holds(&mut vault, true, &[]);
    let report = vault.tick_after(901_000);
    let own = |receipt: &&core_gate::types::Receipt| receipt.verb == verbs::PULL && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack;
    let ended: Vec<_> = report.receipts.iter().filter(own).map(|receipt| receipt.word.clone()).collect();
    assert_eq!(ended, vec![Some(words::PAUSED_LOGIN_REFUSED)], "the armed pull's receipt names the refused login: {report:?}");
}

/// The reading's line 39: an attach of a live account exactly as it is attached writes nothing: its cursor, its
/// state and its armed pull stay as they are.
#[test]
fn an_attach_of_a_live_account_as_it_is_attached_writes_nothing_and_keeps_its_cursor() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    let row = |vault: &mut proofs_host::Vault| stored(vault).into_iter().find(|(key, _)| key.table == kinds::ACCOUNT).map(|(_, row)| (row.version(), row.read_in_form::<pack_calendar::forms::AccountRow>().expect("the account's row").cursor)).expect("the account's row is stored");
    let before = row(&mut vault);
    assert!(before.1.is_some(), "the pull kept the listing's cursor");
    let same = AccountArgs { connector: crate::wire_filler::FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None };
    let again: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &same);
    assert!(again.attached && again.account == account);
    assert_eq!(row(&mut vault), before, "the same attach wrote no row");
}

/// The reading's line 20, its second half: an event found in talk that names no UID is named by its evidence, in any
/// order and said once or twice, so finding the same talk again gives the same event and no second one.
#[test]
fn an_event_found_in_talk_with_no_uid_is_named_by_its_evidence_and_found_again_it_is_the_same_event() {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    let mut vault = opened();
    let talk = |vault: &mut proofs_host::Vault, origin: &[u8]| -> core_pack_api::base::fingerprint::Id {
        let said = PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "lunch on the ninth, then".into(), fields: Default::default(), source: Source::UserStated, level: core_pack_api::rows::scope::level::PRIVATE, written_from: Vec::new(), origin: origin.to_vec() };
        let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&said).expect("plain data"), ..Default::default() };
        let key: core_pack_api::rows::store::RowKey = done_as(vault.owner_frame(PUT_RECORD, frame, home()));
        core_pack_api::base::fingerprint::Id::from_stored(&key.key).expect("a record's key is its id")
    };
    let (one, two) = (talk(&mut vault, b"a first turn of talk"), talk(&mut vault, b"a second turn of talk"));
    let found = EventPut { uid: None, origin: Some(OriginSaid::Dreamer), evidence: vec![one, two], ..timed("unused", "lunch with the team", clock(2026, 3, 9, 12, 0), clock(2026, 3, 9, 13, 0)) };
    let first = put(&mut vault, &found);
    assert!(first.created);
    let again = put(&mut vault, &EventPut { evidence: vec![two, one, two], description: "found a second time".into(), ..found.clone() });
    assert_eq!((again.event, again.created), (first.event, false), "the same evidence names the same event");
    assert_eq!(stored_events(&mut vault), 1);
    let other = put(&mut vault, &EventPut { evidence: vec![one], ..found });
    assert!(other.created && other.event != first.event, "other evidence is another event");
}

/// The reading's line 26: what a connector hands over is data. A resource the listing did not name is not imported,
/// and the listing's cursor is kept only when every listed resource came (a fetch that came short is no whole view
/// and moves no cursor).
#[test]
fn a_pull_imports_only_what_its_listing_named_and_keeps_the_cursor_only_when_every_listed_resource_came() {
    let (mut vault, account) = opened_with_an_account();
    let cursor = |vault: &mut proofs_host::Vault| stored(vault).into_iter().find(|(key, _)| key.table == kinds::ACCOUNT).and_then(|(_, row)| row.read_in_form::<pack_calendar::forms::AccountRow>().ok()).expect("the account's row").cursor;
    let listed = ("/calendars/team-0001/kept.ics".to_owned(), "\"etag-1\"".to_owned(), resource(KEPT, "the event the listing names", "20260312T090000Z", "20260312T100000Z"));
    let short = ("/calendars/team-0001/lost.ics".to_owned(), "\"etag-1\"".to_owned(), Vec::new());
    let unlisted = (format!("{}other.ics", crate::wire_filler::UNLISTED), "\"etag-1\"".to_owned(), resource(LOST, "an event nobody listed", "20260313T090000Z", "20260313T100000Z"));
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources: vec![listed.clone(), short, unlisted.clone()] });
    let came_short = pull(&mut vault, account);
    assert_eq!((came_short.listed, came_short.import.landed), (2, 1), "the listed event lands, the one nobody listed does not: {came_short:?}");
    assert_eq!(stored_events(&mut vault), 1);
    assert_eq!(cursor(&mut vault), None, "a fetch that came short moves no cursor");
    let _: crate::wire_filler::Far = owner(&mut vault, crate::wire_filler::SET, &crate::wire_filler::Far { login_refused: false, resources: vec![listed, unlisted] });
    pull(&mut vault, account);
    assert_eq!(cursor(&mut vault).as_deref(), Some("sync-token-0001"), "every listed resource came: the cursor is kept");
    assert_eq!(stored_events(&mut vault), 1);
}

/// The reading's line 50, the stand-in's side: a pull asks the connector for its account's own calendar. An account
/// of another calendar gets nothing of the first one's.
#[test]
fn a_pull_asks_the_connector_for_its_own_calendar_and_lands_nothing_of_another() {
    let (mut vault, _account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    let other: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { connector: crate::wire_filler::FILLER, system: "caldav:other-0001".to_owned(), calendar: "/calendars/other-0001/".to_owned(), read_only: true, own_address: None });
    let pulled = pull(&mut vault, other.account);
    assert_eq!((pulled.listed, pulled.import.landed), (0, 0), "{pulled:?}");
    assert_eq!(stored_events(&mut vault), 0);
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

/// The reading's line 42, one of its doors: `calendar.account.pause` is a state of the account's row. A paused
/// account's armed pull does not fire; the attach of the same account takes it up again and arms its pull.
#[test]
fn a_paused_account_is_not_pulled_by_itself_and_its_attach_takes_it_up_again() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    let paused: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_PAUSE, &AccountRef { account });
    assert!(paused.attached && paused.paused);
    let own = |receipt: &&core_gate::types::Receipt| receipt.verb == verbs::PULL && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack;
    assert_eq!(vault.tick_after(901_000).receipts.iter().filter(own).count(), 0, "a paused account's pull does not fire");
    assert_eq!(stored_events(&mut vault), 0);
    let same = AccountArgs { connector: crate::wire_filler::FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None };
    let again: pack_calendar::forms::AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &same);
    assert!(again.attached && !again.paused);
    assert_eq!(vault.tick_after(901_000).receipts.iter().filter(own).count(), 1, "taken up again, its pull fires");
    assert_eq!(stored_events(&mut vault), 1);
}

/// The reading's line 38: the cadence of the pull is a Setting at the account's own row. A value set there with the
/// core's verb is the one the account's next pull is armed by; another account keeps the vault's value.
#[test]
fn the_cadence_set_at_an_accounts_row_arms_that_accounts_next_pull() {
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    use core_pack_api::decls::setting::Value;
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    let row = core_pack_api::rows::store::RowKey::by_id(kinds::ACCOUNT, account);
    for key in [pack_calendar::keys::PULL_EVERY_SECS_MAX, pack_calendar::keys::PULL_EVERY_SECS_MIN] {
        let set = vault.owner_answer(SET_AT_ROW, &RowSlotValue { at: RowSlot { key, kind: kinds::ACCOUNT, row: row.clone(), person: None }, value: Value::Int(60) }, home());
        assert!(matches!(set, core_gate::CallAnswer::Done { .. }), "the Owner sets the cadence at the account's row: {set:?}");
    }
    pull(&mut vault, account);
    let own = |receipt: &&core_gate::types::Receipt| receipt.verb == verbs::PULL && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack;
    assert_eq!(vault.tick_after(61_000).receipts.iter().filter(own).count(), 1, "the next pull fires a minute later, by the value at the account's row");
}

/// The reading's line 42, one of its doors: `calendar.titles` tells each occurrence of a window with its event's
/// title and its times, as `calendar.occurrences` walks them, and no other word of an event.
#[test]
fn calendar_titles_tells_each_occurrence_with_its_title_and_times_and_no_other_word_of_the_event() {
    use pack_calendar::forms::{OccurrencesQuery, Titles};
    let mut vault = opened();
    let (master, moved, _dropped) = standup_with_one_exception_and_one_cancelled_occurrence(&mut vault);
    let query = OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.to_owned(), cursor: None };
    let titles: Titles = owner(&mut vault, verbs::TITLES, &query);
    let walked = occurrences(&mut vault, BERLIN);
    assert_eq!(titles.items.iter().map(|item| (item.event, item.start, item.end, item.all_day)).collect::<Vec<_>>(), walked.items.iter().map(|item| (item.event, item.start, item.end, item.all_day)).collect::<Vec<_>>(), "the same occurrences as calendar.occurrences");
    assert_eq!(titles.items.iter().map(|item| (item.event, item.title.as_str())).collect::<Vec<_>>(), vec![(master, "weekly stand-up"), (moved, "stand-up, moved"), (master, "weekly stand-up"), (master, "weekly stand-up")]);
    let bytes = postcard::to_allocvec(&titles).expect("plain data");
    assert!(!proofs_host::holds(&bytes, b"what each of us does this week"), "the answer holds no description");
}

/// The reading's line 21, its second half: a detached occurrence is named by its series and the start it replaces,
/// in a frame no UID of a text can spell. A plain event whose own UID reads like "series, a slash, a start" is an
/// event of its own beside that occurrence, and neither takes the other's place.
#[test]
fn a_detached_occurrence_and_a_plain_event_whose_uid_spells_its_name_are_two_events() {
    let mut vault = opened();
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//rules//EN\r\n\
BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260302T090000Z\r\nDTEND:20260302T093000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:the stand-up\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nRECURRENCE-ID:20260309T090000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260309T100000Z\r\nDTEND:20260309T103000Z\r\nSUMMARY:the stand-up, one hour later\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:series-0002@example.com/1773046800\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260320T090000Z\r\nDTEND:20260320T100000Z\r\nSUMMARY:a plain event with a telling name\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let landed = import(&mut vault, text.into(), false);
    assert_eq!((landed.landed, landed.refused), (3, 0), "{landed:?}");
    assert_eq!(stored_events(&mut vault), 3);
}

/// The reading's line 42, one of its doors: `calendar.passport.read` tells how each system knows one event (the
/// admitted passport and the one that waits) and nothing else of it; an event of another place reads as none.
#[test]
fn calendar_passport_read_tells_the_admitted_and_the_waiting_passport_of_an_event_and_none_of_another_place() {
    use pack_calendar::forms::PassportsSeen;
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let file = "file:other-0001.ics";
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: file.to_owned(), text: resource(KEPT, "the event as the file says it", "20260312T110000Z", "20260312T120000Z"), whole_view: false });
    let seen: PassportsSeen = owner(&mut vault, verbs::PASSPORT_READ, &EventRef { event: event_of(KEPT) });
    let mut told: Vec<(&str, bool, bool, bool)> = seen.passports.iter().map(|passport| (passport.system.as_str(), passport.admitted, passport.present, passport.outbound)).collect();
    told.sort_unstable();
    assert_eq!(told, vec![(TEAM, true, true, false), (file, false, true, false)], "{seen:?}");
    assert_eq!(seen.event, event_of(KEPT));
    let elsewhere_asked = vault.owner_answer(verbs::PASSPORT_READ, &EventRef { event: event_of(KEPT) }, elsewhere());
    assert_eq!(refused(elsewhere_asked).word, words::NO_SUCH_EVENT, "an event of another place reads as none");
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
