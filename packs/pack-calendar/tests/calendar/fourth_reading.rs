//! The doors of the fourth reading's lines on the import and the wire: a resource that is renamed, a detached
//! occurrence that vanishes, an id that is a feed's location, a decline on two machines, the review of what Memory
//! holds as proposed.

use crate::set_up::*;
use crate::wire_filler::{Far, SET};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::TABLE_CLAIM;
use pack_calendar::forms::StatusSaid;
use proofs_host::Vault;

/// What the collection with sync tokens holds from now on: each resource by its own name, mark and text.
fn synced_holds_as(vault: &mut Vault, resources: &[(&str, &str, Vec<u8>)]) {
    let resources = resources.iter().map(|(name, mark, text)| (format!("/sync/team-0001/{name}.ics"), format!("\"etag-{mark}\""), text.clone())).collect();
    let _: Far = owner(vault, SET, &Far { login_refused: false, resources });
}

fn claim_rows(vault: &mut Vault) -> Vec<(core_pack_api::rows::store::RowKey, Id)> {
    stored(vault).into_iter().filter(|(key, _)| key.table == TABLE_CLAIM).map(|(key, row)| (key, row.version())).collect()
}

const RENAMED_UID: &str = "renamed-0001@example.com";

/// An unchanged event seen at ANOTHER resource (a rename at the service: the same UID, SEQUENCE and content under
/// a new href, the old href gone): the vault remembers the new resource and its revision with the cursor, and
/// rewrites no claim of the event. When that resource is gone later, the event is ended.
#[test]
fn an_unchanged_event_seen_at_another_resource_is_known_there_no_claim_is_rewritten_and_it_is_ended_when_that_resource_is_gone() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let text = resource(RENAMED_UID, "the weekly review", "20260312T090000Z", "20260312T100000Z");
    synced_holds_as(&mut vault, &[("a", "1", text.clone())]);
    assert_eq!(pull_settled(&mut vault, account).import.landed, 1);
    let event = event_of(RENAMED_UID);
    let claims = claim_rows(&mut vault);
    // The rename: A is gone, B holds the same text.
    synced_holds_as(&mut vault, &[("b", "2", text)]);
    let renamed = pull_settled(&mut vault, account);
    assert_eq!((renamed.fetched, renamed.import.unchanged, renamed.import.updated, renamed.import.cancelled), (1, 1, 0, 0), "{renamed:?}");
    assert_eq!(read(&mut vault, event).status, StatusSaid::Confirmed, "the event stands: its text is carried at another resource");
    assert_eq!(claim_rows(&mut vault), claims, "no claim of the event is rewritten");
    // The listing names B at the revision the vault now holds it at: it is not fetched again.
    let quiet = pull_settled(&mut vault, account);
    assert_eq!((quiet.fetched, quiet.import.cancelled), (0, 0), "{quiet:?}");
    // B disappears: the event is ended.
    synced_holds_as(&mut vault, &[]);
    let gone = pull_settled(&mut vault, account);
    assert_eq!(gone.import.cancelled, 1, "the tombstone of the resource the event moved to ends it: {gone:?}");
    assert_eq!(read(&mut vault, event).status, StatusSaid::Cancelled);
}

const SERIES_UID: &str = "series-0002@example.com";
/// The occurrence of 9 March moved to 10 March 13:00 UTC, and the occurrence of 16 March cancelled, each as a
/// detached instance of the series' own UID.
const MOVED: &str = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nRECURRENCE-ID:20260309T080000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260310T130000Z\r\nDTEND:20260310T133000Z\r\nSUMMARY:the stand-up of the week\\, moved\r\nEND:VEVENT\r\n";
const DROPPED: &str = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nRECURRENCE-ID:20260316T080000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260316T080000Z\r\nDTEND:20260316T083000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:the stand-up of the week\\, dropped\r\nEND:VEVENT\r\n";

/// One resource, one UID: a series on every Monday from 2 March 2026 08:00 UTC, with these detached instances.
fn series_with(instances: &str) -> Vec<u8> {
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//caldav//EN\r\nBEGIN:VEVENT\r\nUID:{SERIES_UID}\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260302T080000Z\r\nDTEND:20260302T083000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nSUMMARY:the stand-up of the week\r\nEND:VEVENT\r\n{instances}END:VCALENDAR\r\n").into_bytes()
}

/// A detached occurrence that VANISHED from its source no longer masks its master (old `crates/oneiron/src/
/// calendar/ingest/admission.rs`: the mask is retracted with the absence's cancel): the master's own occurrence
/// is visible and busy again. An occurrence the source still carries as cancelled stays cancelled.
#[test]
fn a_detached_occurrence_that_vanished_from_its_source_no_longer_masks_its_master_and_one_the_source_still_carries_as_cancelled_stays_cancelled() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let week = 7 * 24 * 3600;
    let (first, moved_to) = (1_772_438_400, 1_773_147_600);
    let starts = |vault: &mut Vault| occurrences(vault, "UTC").items.iter().map(|item| item.start.utc).collect::<Vec<_>>();
    let busy_starts = |vault: &mut Vault| busy(vault, "UTC").spans.iter().map(|span| span.start.utc).collect::<Vec<_>>();
    synced_holds_as(&mut vault, &[("series", "1", series_with(&format!("{MOVED}{DROPPED}")))]);
    let landed = pull_settled(&mut vault, account);
    assert_eq!((landed.import.landed, landed.import.refused), (3, 0), "the series and its two detached instances: {landed:?}");
    assert_eq!(starts(&mut vault), vec![first, moved_to, first + 3 * week, first + 4 * week], "9 March is moved and 16 March is cancelled");
    // The source no longer carries the moved instance; it still carries the cancelled one.
    synced_holds_as(&mut vault, &[("series", "2", series_with(DROPPED))]);
    let after = pull_settled(&mut vault, account);
    assert_eq!(after.import.cancelled, 1, "the vanished instance is ended by its absence: {after:?}");
    let expected = vec![first, first + week, first + 3 * week, first + 4 * week];
    assert_eq!(starts(&mut vault), expected, "the master's own occurrence of 9 March is visible again, and 16 March stays cancelled");
    assert_eq!(busy_starts(&mut vault), expected, "and it is busy again");
}

/// Sentence 9, a secret leaving (the second reading's line on a feed's location; the old pull request 10347): a
/// private feed's location WITHOUT a scheme, a host and a path with its secret token, is refused as an account's
/// id as a link is, and no stored row holds it: no row of the pack, no kept input of the refused call, no receipt.
/// An id a connector mints, with a slash in it and no host before it, is taken.
#[test]
fn a_private_feeds_location_without_a_scheme_is_refused_as_an_accounts_id_and_no_row_input_or_receipt_holds_it() {
    use pack_calendar::forms::{AccountArgs, AccountSeen};
    use pack_calendar::{verbs, words};
    let (mut vault, _account) = opened_with_an_account();
    let named = |system: &str, calendar: &str| AccountArgs { connector: crate::wire_filler::FILLER, system: system.to_owned(), calendar: calendar.to_owned(), read_only: true, own_address: None };
    let locations = [
        ("caldav:other-0001", "calendar.example.com/feeds/stand-in-token-0002/basic.ics"),
        ("calendar.example.com/private-stand-in-token-0003/basic.ics", "/calendars/other-0001/"),
        ("caldav:other-0001", "//calendar.example.com/feeds/stand-in-token-0004/basic.ics"),
        ("caldav:other-0001", "Calendar.Example.com:8443/basic.ics?token=stand-in-token-0005"),
    ];
    for (system, calendar) in locations {
        assert_eq!(proofs_host::refused(vault.owner_answer(verbs::ACCOUNT_ATTACH, &named(system, calendar), home())).word, words::BAD_VALUE, "{system} {calendar}");
    }
    for secret_shaped in [&b"stand-in-token-0002"[..], b"stand-in-token-0003", b"stand-in-token-0004", b"stand-in-token-0005", b"calendar.example.com", b"Calendar.Example.com"] {
        let holding = vault.tables_holding(secret_shaped);
        vault.reopen();
        assert!(holding.is_empty(), "{:?} of a refused attach is stored in {holding:?}", String::from_utf8_lossy(secret_shaped));
    }
    let taken: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &named("caldav:minted-0001", "calendars/minted-0001/2026"));
    assert!(taken.attached, "an id with a slash and no host before it is a connector's opaque id");
}

/// A vault with the pack and the tests' filler, one account attached BOTH WAYS at a collection with sync tokens
/// and admitted by the Owner, one event made by hand and pushed there, the push settled and the calendar pulled
/// once. Answers the vault, the account and the event.
fn opened_with_an_event_pushed_to_a_synced_calendar(cancelled: bool) -> (Vault, Id, Id) {
    use pack_calendar::forms::{AccountArgs, AccountSeen, EventPutOutput, EventRef, PushArgs};
    use pack_calendar::{body, declaration, verbs};
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(proofs_host::Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { read_only: false, ..synced_account() });
    admit(&mut vault, attached.account);
    let made = put(&mut vault, &timed(WRITTEN_UID, "the review of the plan", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    if cancelled {
        let _: EventPutOutput = owner(&mut vault, verbs::EVENT_CANCEL, &EventRef { event: made.event });
    }
    let version = read(&mut vault, made.event).version;
    let pushed = vault.owner_answer(verbs::PUSH, &PushArgs { event: made.event, account: attached.account, version, destination_revision: None }, home());
    vault.done_or_confirmed(pushed, &verbs::PUSH);
    vault.ticks(8);
    vault.tick_after(901_000);
    let seen = read(&mut vault, made.event);
    assert!(seen.passports.len() == 1 && seen.passports[0].outbound && seen.passports[0].admitted, "the push is settled: {seen:?}");
    pull(&mut vault, attached.account);
    (vault, attached.account, made.event)
}

const WRITTEN_UID: &str = "written-0001@example.com";

/// The PROVED tombstone of a calendar the vault wrote to is carried (old `crates/oneiron/src/calendar/ingest/
/// admission.rs`: "a written-to calendar's tombstone cancels an EVENT no inbound source carries by itself"). The
/// host deletes the pushed event in their own calendar; the service's listing says its resource is gone; the
/// event is ended on the source's own cancel. A person wrote the event, so the cancel waits for the Owner's review
/// and his settle ends it.
#[test]
fn the_hosts_own_delete_in_a_calendar_the_vault_wrote_to_ends_the_event_on_the_services_tombstone() {
    let (mut vault, account, event) = opened_with_an_event_pushed_to_a_synced_calendar(false);
    synced_holds_as(&mut vault, &[]);
    let gone = pull(&mut vault, account);
    assert_eq!((gone.import.cancelled, gone.import.proposed), (1, 1), "the tombstone of the written-to calendar is carried: {gone:?}");
    settle_system(&mut vault, SYNCED);
    let seen = read(&mut vault, event);
    assert_eq!((seen.status, seen.status_basis), (StatusSaid::Cancelled, Some(pack_calendar::forms::StatusBasis::ImportedCancel)), "the host's delete ended the event: {seen:?}");
}

/// The echo of the pack's OWN cancelled write is not the host's delete: a service that keeps a cancelled event as
/// a deleted one reports that write as a tombstone. The person took the event up again here; the tombstone ends
/// nothing and nothing waits.
#[test]
fn the_tombstone_that_is_the_echo_of_the_packs_own_cancelled_write_ends_nothing() {
    let (mut vault, account, event) = opened_with_an_event_pushed_to_a_synced_calendar(true);
    let _ = put(&mut vault, &timed(WRITTEN_UID, "the review of the plan", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    assert_eq!(read(&mut vault, event).status, StatusSaid::Confirmed);
    synced_holds_as(&mut vault, &[]);
    let gone = pull(&mut vault, account);
    assert_eq!((gone.import.cancelled, gone.import.proposed), (0, 0), "the pack's own cancelled write came back as a tombstone: {gone:?}");
    let seen = read(&mut vault, event);
    assert!(seen.status == StatusSaid::Confirmed && !seen.proposed, "{seen:?}");
}

/// What a machine holds of `words`: the pack's and Memory's tables whose rows hold them, and the large bytes.
fn holding(vault: &mut Vault, words: &[u8]) -> (Vec<String>, Vec<String>) {
    let rows: Vec<String> = vault.tables_holding(words).into_iter().filter(|table| table.starts_with("calendar.") || table.starts_with("memory.")).collect();
    vault.reopen();
    let bytes = vault.large_bytes_holding(words);
    vault.reopen();
    (rows, bytes)
}

/// The decline replicates (the second reading's line on the declined revision): a plain delete of a row does not
/// travel, so a declined revision's row is put again as a terminal state WITHOUT content, which the other
/// machines take. After the decline and one exchange a second machine holds neither the declined text nor its
/// bytes; the admitted revision's text stays on both.
#[test]
fn a_declined_revision_leaves_neither_its_text_nor_its_bytes_on_a_second_machine_after_the_exchange() {
    let mut vault = opened();
    let mut second = vault.pair_a_second_machine();
    // The second machine holds a full copy: rows of content reach it, each with the large bytes it uses.
    vault.give_a_full_copy(&mut second);
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    import(&mut vault, team_file(1, "the review, moved"), false);
    vault.exchange_with(&mut second);
    let (rows, bytes) = holding(&mut second, b"the review, moved");
    assert!(rows.iter().any(|table| table.starts_with("calendar.source_text")) && !bytes.is_empty(), "before the decline the second machine holds the waiting revision's row and its bytes: {rows:?} {bytes:?}");
    settle(&mut vault, false);
    vault.exchange_with(&mut second);
    second.ticks(8);
    for (machine, name) in [(&mut vault, "the first machine"), (&mut second, "the second machine")] {
        let (rows, bytes) = holding(machine, b"the review, moved");
        assert!(rows.is_empty() && bytes.is_empty(), "{name} holds the declined revision still: rows {rows:?}, large bytes {bytes:?}");
        let (rows, bytes) = holding(machine, b"quarterly review");
        assert!(!rows.is_empty() && !bytes.is_empty(), "{name} keeps the admitted revision's text");
    }
}

/// The admission that counts is Memory's own verdict on each claim (the second reading's line; need CAL-N6). A
/// member sets the import Setting at the account's row under a Grant of the Owner's that names the key: the pack
/// reads the Setting as set, but Memory counts only the Owner's own set and holds what the pull states as
/// PROPOSED. The review names every such event, so nothing waits unseen, and the Owner's settle accepts its claims.
/// Inside the pull's own act the pack cannot read that verdict (need CAL-N6), so the revision lands waiting and the
/// pack's own work at the next tick settles nothing Memory did not approve.
#[test]
fn the_review_names_an_event_whose_claims_memory_holds_as_proposed_also_when_the_packs_own_row_says_admitted_and_the_owners_settle_accepts_them() {
    use core_gate::CallAnswer;
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET, SET_AT_ROW};
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_calendar::forms::{ReviewList, ReviewRef};
    use pack_calendar::{keys, kinds, verbs};
    let (mut vault, account) = opened_with_an_account();
    let member = vault.let_in("a member with the key", Some(home()));
    vault.give(Holder::person(member.person), None, &[SET, proofs_host::setting_key_power(&keys::IMPORT_SETTLES).expect("the power of a key")], Reach::At(home()));
    let admission = RowSlotValue { at: RowSlot { key: keys::IMPORT_SETTLES, kind: kinds::ACCOUNT, row: core_pack_api::rows::store::RowKey::by_id(kinds::ACCOUNT, account), person: None }, value: core_pack_api::decls::setting::Value::Bool(true) };
    match vault.call_as(&member.key, SET_AT_ROW, &admission, home()) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            vault.answer_the_ask_of(held);
            vault.ticks(8);
        }
        other => panic!("the member's set under a Grant that names the key: {other:?}"),
    }
    far_holds(&mut vault, false, &["delegated-0001@example.com"]);
    let pulled = pull(&mut vault, account);
    assert_eq!((pulled.import.landed, pulled.import.proposed), (1, 1), "the Setting reads as set, and the revision lands waiting all the same: {pulled:?}");
    vault.ticks(8);
    let event = event_of("delegated-0001@example.com");
    assert!(read(&mut vault, event).proposed, "Memory holds the claims as proposed: only the Owner's own set admits");
    let waits: ReviewList = owner(&mut vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() });
    assert_eq!(waits.events, vec![event], "the review names the event: nothing waits unseen");
    assert_eq!(settle_system(&mut vault, TEAM).events, 1);
    let seen = read(&mut vault, event);
    assert!(!seen.proposed && seen.passports.len() == 1 && seen.passports[0].admitted, "the Owner's settle accepted what waited: {seen:?}");
    let after: ReviewList = owner(&mut vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() });
    assert!(after.events.is_empty());
}

/// A cadence too large to name a moment (the second reading's line on the pull's arithmetic): the seconds between
/// two pulls are a Setting, and any whole number may stand there. The arming neither panics nor wraps to an earlier
/// time: the attach is refused in the pack's word, and the why names the keys.
#[test]
fn a_cadence_too_large_to_name_a_moment_is_refused_with_the_names_of_its_keys_and_neither_panics_nor_wraps() {
    use core_pack_api::decls::setting::Value;
    use pack_calendar::{keys, verbs, words};
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(proofs_host::Build::default().with_pack(pack_calendar::declaration(), pack_calendar::body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&pack_calendar::declaration());
    vault.install(&filler_declaration);
    for key in [keys::PULL_EVERY_SECS_MAX, keys::PULL_EVERY_SECS_MIN] {
        let set = vault.set(None, key, Value::Int(i64::MAX));
        vault.done_or_confirmed(set, &core_pack_api::base::register::Name::new("setting.set"));
    }
    let refusal = proofs_host::refused(vault.owner_answer(verbs::ACCOUNT_ATTACH, &synced_account(), home()));
    assert_eq!(refusal.word, words::BAD_VALUE, "{refusal:?}");
    assert!(refusal.why.contains("calendar.pull.every_secs_min"), "the refusal names the key that lets the attach through: {}", refusal.why);
}

/// An event with no SUMMARY, or an empty one, is named by its UID (old `crates/oneiron/src/calendar/ingest/
/// admission.rs`, `event_name`: "SUMMARY, with a UID fallback"): an import writes no event with an empty name.
#[test]
fn an_imported_event_with_no_summary_or_an_empty_one_is_named_by_its_uid() {
    let mut vault = opened();
    let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//team//EN\r\nBEGIN:VEVENT\r\nUID:unnamed-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nDTEND:20260312T100000Z\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:unnamed-0002@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260313T090000Z\r\nDTEND:20260313T100000Z\r\nSUMMARY:\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    assert_eq!(import(&mut vault, text.as_bytes().to_vec(), false).landed, 2);
    settle(&mut vault, true);
    for uid in ["unnamed-0001@example.com", "unnamed-0002@example.com"] {
        assert_eq!(read(&mut vault, event_of(uid)).summary, uid, "the event is named by its UID");
    }
}

/// One resource holds one UID (a CalDAV resource is one event with its detached instances). A fetched resource
/// that holds two, or a UID that two resources of one fetch both hold, is a view the pull cannot take as settled:
/// what reads is imported, but the cursor does not move, so the next pull lists from where this one did.
#[test]
fn a_fetched_resource_that_holds_more_than_its_one_uid_does_not_move_the_accounts_cursor() {
    let (mut vault, account) = opened_with_a_synced_account();
    let account_row = |vault: &mut Vault| -> pack_calendar::forms::AccountRow { stored(vault).into_iter().find(|(key, _)| key.table == pack_calendar::kinds::ACCOUNT).and_then(|(_, row)| row.read_in_form().ok()).expect("the account's row") };
    let two_in_one = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//caldav//EN\r\nBEGIN:VEVENT\r\nUID:first-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nDTEND:20260312T100000Z\r\nSUMMARY:the first\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:second-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260313T090000Z\r\nDTEND:20260313T100000Z\r\nSUMMARY:the second\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    synced_holds_as(&mut vault, &[("two", "1", two_in_one.as_bytes().to_vec())]);
    let pulled = pull(&mut vault, account);
    assert_eq!(pulled.fetched, 1, "{pulled:?}");
    assert_eq!(account_row(&mut vault).cursor, None, "a resource with two UIDs is no settled view: the cursor stays where it was");
    // The same UID in two resources of one fetch: the cursor stays as well.
    let one = resource("twice-0001@example.com", "held twice", "20260312T090000Z", "20260312T100000Z");
    synced_holds_as(&mut vault, &[("a", "1", one.clone()), ("b", "1", one)]);
    pull(&mut vault, account);
    assert_eq!(account_row(&mut vault).cursor, None, "a UID that two resources hold is no settled view either");
    // A view that keeps the rule moves it.
    synced_holds(&mut vault, &[("kept-0001@example.com", "v1")]);
    pull(&mut vault, account);
    assert!(account_row(&mut vault).cursor.is_some(), "one resource, one UID: the cursor moves");
}

/// The rule of another source stands beside the written-to calendar's tombstone: an event that ANOTHER source
/// still carries (here a file whose revision the Owner admitted) is not ended when the host deletes the copy the
/// vault pushed to their calendar.
#[test]
fn the_tombstone_of_a_calendar_the_vault_wrote_to_does_not_end_an_event_another_source_still_carries() {
    use pack_calendar::forms::{AccountArgs, AccountSeen, PushArgs};
    use pack_calendar::{body, declaration, verbs};
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(proofs_host::Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { read_only: false, ..synced_account() });
    admit(&mut vault, attached.account);
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    let event = event_of(REVIEW_UID);
    let version = read(&mut vault, event).version;
    let pushed = vault.owner_answer(verbs::PUSH, &PushArgs { event, account: attached.account, version, destination_revision: None }, home());
    vault.done_or_confirmed(pushed, &verbs::PUSH);
    vault.ticks(8);
    vault.tick_after(901_000);
    let seen = read(&mut vault, event);
    assert!(seen.passports.iter().any(|passport| passport.outbound && passport.admitted) && seen.passports.iter().any(|passport| !passport.outbound && passport.admitted && passport.present), "the file carries the event and the push is settled: {seen:?}");
    pull(&mut vault, attached.account);
    synced_holds_as(&mut vault, &[]);
    let gone = pull(&mut vault, attached.account);
    assert_eq!((gone.import.cancelled, gone.import.proposed), (0, 0), "another source still carries the event: {gone:?}");
    let seen = read(&mut vault, event);
    assert!(seen.status == StatusSaid::Confirmed && !seen.proposed, "{seen:?}");
}
