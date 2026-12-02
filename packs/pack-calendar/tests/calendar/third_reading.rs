//! The doors of the mends after the third reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use crate::wire_filler::{FILLER, Far, SET};
use core_pack_api::rows::scope::Place;
use pack_calendar::forms::{AccountArgs, AccountRef, AccountSeen, PullOutput, ReviewList, ReviewRef, SettleArgs, SettleOutput, StatusSaid};
use pack_calendar::{verbs, words};
use proofs_host::{Vault, refused};

const KEPT: &str = "kept-0001@example.com";
const LOST: &str = "lost-0001@example.com";

fn team_account() -> AccountArgs {
    AccountArgs { connector: FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None }
}

/// What the far calendar holds from now on, set at `place`: a pull at that place reads it.
fn far_holds_at(vault: &mut Vault, place: Place, uids: &[&str]) {
    let resources = uids.iter().map(|uid| (format!("/calendars/team-0001/{uid}.ics"), format!("\"etag-of-{uid}\""), resource(uid, &format!("event {uid}"), "20260312T090000Z", "20260312T100000Z"))).collect();
    let _: Far = done_as(vault.owner_answer(SET, &Far { login_refused: false, resources }, place));
}

fn waiting_at(vault: &mut Vault, place: Place) -> ReviewList {
    done_as(vault.owner_answer(verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() }, place))
}

fn settle_at(vault: &mut Vault, place: Place) -> SettleOutput {
    let reviewed = waiting_at(vault, place).version;
    done_as(vault.owner_answer(verbs::REVIEW_SETTLE, &SettleArgs { system: TEAM.to_owned(), accept: true, reviewed }, place))
}

/// The third reading's HIGH line, at the attach: a system is held by one account along a line of places. A place
/// inside does not take the system an account of a wider place holds, a wider place does not take the system an
/// account of a place inside it holds, and each refusal's word says which of the two holds it.
#[test]
fn a_system_an_account_of_a_wider_or_of_a_narrower_place_holds_is_not_attached_and_the_word_says_which_holds_it() {
    let (mut vault, at_home) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let below = vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project);
    assert_eq!(refused(below).word, words::SYSTEM_TAKEN_WIDER, "the place above holds the system");
    let _: AccountSeen = owner(&mut vault, verbs::ACCOUNT_DETACH, &AccountRef { account: at_home });
    let inside: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project));
    assert!(inside.attached && inside.account != at_home, "a detached account holds no system");
    let above = vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), home());
    assert_eq!(refused(above).word, words::SYSTEM_TAKEN_NARROWER, "a place inside holds the system");
}

/// The third reading's HIGH line, at its root: a pull's sweep and a review read the events whose row sits AT the
/// call's place, and no event of a place inside it. So the whole view a wider place's account pulls ends no event
/// of a place inside that another account of the same system brought there, and a wider place's settle moves none.
#[test]
fn a_whole_view_pulled_at_a_place_ends_no_event_of_a_place_inside_it_and_a_settle_there_moves_none_of_them() {
    let (mut vault, at_home) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let _: AccountSeen = owner(&mut vault, verbs::ACCOUNT_DETACH, &AccountRef { account: at_home });
    let inside: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project));
    far_holds_at(&mut vault, project, &[KEPT, LOST]);
    let first: PullOutput = done_as(vault.owner_answer(verbs::PULL, &AccountRef { account: inside.account }, project));
    assert_eq!(first.import.landed, 2, "{first:?}");
    // The review of the place above lists none of them, and its settle moves none.
    assert_eq!(waiting_at(&mut vault, home()).events, Vec::new(), "what waits at the project is the project's review");
    assert_eq!(settle_at(&mut vault, home()).events, 0);
    assert_eq!(waiting_at(&mut vault, project).events.len(), 2, "the settle above moved nothing of the project's");
    assert_eq!(settle_at(&mut vault, project).events, 2);
    // The project's account is detached (its events stay, with their passports), and the place above attaches the
    // same system: its whole view lists both events still.
    let _: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_DETACH, &AccountRef { account: inside.account }, project));
    let again: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &team_account());
    far_holds_at(&mut vault, home(), &[KEPT, LOST]);
    let above = pull(&mut vault, again.account);
    assert_eq!((above.import.landed, above.import.cancelled, above.import.proposed), (2, 0, 2), "the place above lands its own two events and ends none of the project's: {above:?}");
    assert_eq!(waiting_at(&mut vault, home()).events.len(), 2, "only its own two wait");
    let event_at_the_project = |uid: &str| {
        let place = postcard::to_allocvec(&project).expect("plain data");
        let origin = core_pack_api::base::fingerprint::Id::of(pack_calendar::purposes::UID, &[&place, uid.as_bytes()]).to_stored();
        core_pack_api::rows::memory::EntityId::of(&[pack_calendar::kinds::EVENT.as_str().as_bytes(), &origin]).0
    };
    for uid in [KEPT, LOST] {
        let seen: pack_calendar::forms::EventSeen = done_as(vault.owner_answer(verbs::READ, &pack_calendar::forms::EventRef { event: event_at_the_project(uid) }, project));
        assert!(!seen.proposed && seen.status == StatusSaid::Confirmed && seen.passports.len() == 1 && seen.passports[0].present, "the project's event stands as its own account left it: {seen:?}");
    }
}

/// The third reading's line 44: only an ADMITTED passport of another system keeps an event that a whole view omits
/// from being ended. A file a member handed in that names the event, and that nobody has reviewed, is no evidence
/// that another calendar carries it. (An admitted one keeps it: `owed::an_absence_is_the_weakest_evidence_...`.)
#[test]
fn a_passport_of_another_source_that_only_waits_does_not_keep_an_event_a_whole_view_omits_from_being_ended() {
    use pack_calendar::forms::{ImportArgs, ImportOutput, StatusBasis};
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT, LOST]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let text = resource(LOST, "the event as a file says it", "20260312T090000Z", "20260312T100000Z");
    let handed_in: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: "handed-in-0001.ics".to_owned(), text, whole_view: false });
    assert_eq!(handed_in.proposed, 1, "the file's revision waits: {handed_in:?}");
    far_holds(&mut vault, false, &[KEPT]);
    let swept = pull(&mut vault, account);
    assert_eq!(swept.import.cancelled, 1, "the whole view that omits it ends it: {swept:?}");
    settle_system(&mut vault, TEAM);
    let ended = read(&mut vault, event_of(LOST));
    assert_eq!((ended.status, ended.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedAbsence)), "{ended:?}");
}

fn own_pulls(report: &core_gate::tick::TickReport) -> usize {
    report.receipts.iter().filter(|receipt| receipt.verb == verbs::PULL && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).count()
}

fn account_row(vault: &mut Vault) -> pack_calendar::forms::AccountRow {
    stored(vault).into_iter().find(|(key, _)| key.table == pack_calendar::kinds::ACCOUNT).and_then(|(_, row)| row.read_in_form().ok()).expect("the account's row is stored")
}

/// The third reading's line 45, by hand: a pull does not undo a person's pause. A pull by hand of a paused account
/// is its person's one pull: the row stays paused and no pull is armed. Only the attach takes the account up again.
#[test]
fn a_pull_by_hand_of_a_paused_account_leaves_it_paused_and_arms_no_pull_and_only_its_attach_takes_it_up_again() {
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    let _: AccountSeen = owner(&mut vault, verbs::ACCOUNT_PAUSE, &AccountRef { account });
    let by_hand = pull(&mut vault, account);
    assert!(by_hand.paused && by_hand.import.landed == 1, "the one pull ran, and the account is still paused: {by_hand:?}");
    assert!(account_row(&mut vault).paused, "the row still says paused");
    assert_eq!(own_pulls(&vault.tick_after(901_000)), 0, "the pull by hand armed nothing");
    let again: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &team_account());
    assert!(again.attached && !again.paused);
    assert_eq!(own_pulls(&vault.tick_after(901_000)), 1, "taken up again by its attach, its pull fires");
}

/// The third reading's line 45, the armed firing that outlives the disarm: the pull was armed on the machine the
/// account was attached on, and its person pauses it on ANOTHER machine, whose disarm finds nothing armed. The
/// firing on the first machine then finds the row paused: it asks the connector nothing, lands nothing, leaves the
/// row paused and is not armed again.
#[test]
fn an_armed_pull_that_outlives_a_pause_made_on_another_machine_lands_nothing_and_leaves_the_account_paused() {
    use core_pack_api::decls::grant::Holder;
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &[KEPT]);
    vault.never_ask_for_reversible_work();
    let person = vault.let_in("a person who holds the calendars", Some(home()));
    vault.give(Holder::person(person.person), None, &[verbs::ACCOUNT_PAUSE], core_pack_api::decls::grant::Reach::At(home()));
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let paused: AccountSeen = done_as(second.call_signed(&person.key, verbs::ACCOUNT_PAUSE, &AccountRef { account }, home()));
    assert!(paused.paused);
    vault.exchange_with(&mut second);
    assert!(account_row(&mut vault).paused, "the pause reached the machine that pulls");
    let fired = vault.tick_after(901_000);
    assert_eq!(own_pulls(&fired), 1, "the pull armed before the pause still fires here: {fired:?}");
    assert_eq!(stored_events(&mut vault), 0, "and lands nothing");
    assert!(account_row(&mut vault).paused, "the firing did not undo the pause");
    assert_eq!(own_pulls(&vault.tick_after(901_000)), 0, "and it is not armed again");
}

/// The second reading's line 28, the half that was left: what is kept of a calendar text for an event carries the
/// calendar's opening lines and the zone rules the event's time was said under, exact, so the kept text reads
/// alone. (The crate's own test proves that no line of another event and no zone it does not name is kept.)
#[test]
fn the_kept_text_of_an_imported_event_carries_the_calendars_opening_lines_and_the_zone_its_time_was_said_under() {
    let mut vault = opened();
    let opening = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//zones//EN\r\n";
    let zone = "BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n";
    let event = "BEGIN:VEVENT\r\nUID:zoned-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART;TZID=Europe/Berlin:20260304T100000\r\nDTEND;TZID=Europe/Berlin:20260304T110000\r\nSUMMARY:a zoned event\r\nEND:VEVENT\r\n";
    let landed = import(&mut vault, format!("{opening}{zone}{event}END:VCALENDAR\r\n").into_bytes(), false);
    assert_eq!(landed.landed, 1, "{landed:?}");
    let large = vault.large_bytes_holding(format!("{opening}{zone}{event}END:VCALENDAR\r\n").as_bytes());
    vault.reopen();
    assert!(large.iter().any(|tables| tables.contains("calendar.source_text")), "the kept text holds the opening lines, the zone and the event, exact: {large:?}");
}

/// The second reading's line 25: a pull goes on from the cursor the last whole batch left. From it the service
/// lists what changed and what is gone: only a changed resource is fetched, and the event of a resource the service
/// says is gone is cancelled on the basis of the SOURCE'S OWN CANCEL (old `ingest/admission.rs`: a provider's
/// tombstone is the source's report of the UID cancelled; an omission from a whole view is "absent"). A cursor the
/// service no longer knows is dropped and nothing is read as changed or gone; the next pull lists the calendar
/// whole and fetches only a resource whose revision the vault does not hold (the ETags are honoured). The event
/// whose resource is there again has its passport live again, and the source's cancel stands (the old rule: a
/// live revision ends an absence's cancel and no other).
#[test]
fn a_pull_goes_on_from_its_stored_cursor_fetches_only_what_changed_ends_what_is_gone_and_lists_whole_again_when_the_service_no_longer_knows_the_cursor() {
    use pack_calendar::forms::StatusBasis;
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let cursor = |vault: &mut Vault| stored(vault).into_iter().find(|(key, _)| key.table == pack_calendar::kinds::ACCOUNT).and_then(|(_, row)| row.read_in_form::<pack_calendar::forms::AccountRow>().ok()).expect("the account's row").cursor;
    synced_holds(&mut vault, &[(KEPT, "a"), (LOST, "a")]);
    let first = pull_settled(&mut vault, account);
    assert_eq!((first.listed, first.fetched, first.import.landed), (2, 2, 2), "{first:?}");
    assert_eq!(cursor(&mut vault).as_deref(), Some("sync-token-1"));
    // Nothing changed since the cursor: nothing is listed, fetched or written.
    let idle = pull_settled(&mut vault, account);
    assert_eq!((idle.listed, idle.fetched, idle.import.clone()), (0, 0, Default::default()), "{idle:?}");
    // One resource changes and the other is removed: the listing from the cursor names the one and says the other gone.
    synced_holds(&mut vault, &[(KEPT, "b")]);
    let delta = pull_settled(&mut vault, account);
    assert_eq!((delta.listed, delta.fetched, delta.import.updated, delta.import.cancelled, delta.import.unchanged), (1, 1, 1, 1, 0), "{delta:?}");
    let gone = read(&mut vault, event_of(LOST));
    assert_eq!((gone.status, gone.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedCancel)), "a tombstone is the source's own cancel: {gone:?}");
    assert!(gone.passports.len() == 1 && !gone.passports[0].present, "and its passport says the system no longer carries it: {gone:?}");
    assert_eq!(read(&mut vault, event_of(KEPT)).summary, "event kept-0001@example.com as of b");
    assert_eq!(cursor(&mut vault).as_deref(), Some("sync-token-2"));
    // The service forgets the token (three states later; the lost event is back in the last): the cursor is dropped
    // and nothing is read as changed or gone.
    for _ in 0..2 {
        synced_holds(&mut vault, &[(KEPT, "b")]);
    }
    synced_holds(&mut vault, &[(KEPT, "b"), (LOST, "a")]);
    let unknown = pull_settled(&mut vault, account);
    assert_eq!((unknown.listed, unknown.fetched, unknown.import.clone()), (0, 0, Default::default()), "{unknown:?}");
    assert_eq!(cursor(&mut vault), None, "a cursor the service no longer knows is dropped");
    assert_eq!(read(&mut vault, event_of(LOST)).status, StatusSaid::Cancelled);
    // The next pull lists the calendar whole: the resource at the revision the vault holds is not fetched again;
    // the resource that is there again is fetched, its passport is live again, and the source's cancel stands.
    let whole = pull_settled(&mut vault, account);
    assert_eq!((whole.listed, whole.fetched, whole.import.unchanged, whole.import.updated, whole.import.cancelled), (2, 1, 1, 1, 0), "{whole:?}");
    let again = read(&mut vault, event_of(LOST));
    assert!(again.passports.len() == 1 && again.passports[0].present && again.passports[0].admitted, "{again:?}");
    assert_eq!((again.status, again.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedCancel)), "a live revision ends an absence's cancel and no other: {again:?}");
    assert_eq!(cursor(&mut vault).as_deref(), Some("sync-token-5"));
}

/// Line 25's twin, found in the mend: a listing from a cursor names a resource that changed; an event the vault
/// holds under that resource which its new text no longer carries (a detached occurrence taken out of its series'
/// resource) is ended by absence, as a whole view would end it. The series itself is carried and stays.
#[test]
fn an_event_that_a_changed_resource_no_longer_carries_is_ended_also_when_the_listing_comes_from_a_cursor() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    let series = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260302T090000Z\r\nDTEND:20260302T093000Z\r\nRRULE:FREQ=WEEKLY\r\nSUMMARY:the stand-up\r\nEND:VEVENT\r\n";
    let moved = "BEGIN:VEVENT\r\nUID:series-0002@example.com\r\nRECURRENCE-ID:20260309T090000Z\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260310T140000Z\r\nDTEND:20260310T143000Z\r\nSUMMARY:the stand-up, moved\r\nEND:VEVENT\r\n";
    let holds = |vault: &mut Vault, etag: &str, events: &str| {
        let text = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//caldav//EN\r\n{events}END:VCALENDAR\r\n").into_bytes();
        let _: Far = owner(vault, SET, &Far { login_refused: false, resources: vec![("/sync/team-0001/series.ics".to_owned(), etag.to_owned(), text)] });
    };
    holds(&mut vault, "\"etag-1\"", &format!("{series}{moved}"));
    let first = pull(&mut vault, account);
    assert_eq!((first.import.landed, stored_events(&mut vault)), (2, 2), "the series and its moved occurrence: {first:?}");
    holds(&mut vault, "\"etag-2\"", series);
    let delta = pull(&mut vault, account);
    assert_eq!((delta.listed, delta.fetched, delta.import.unchanged, delta.import.cancelled), (1, 1, 1, 1), "the series is as it was, its occurrence is ended: {delta:?}");
}

/// Found by reading line 25's mend again: a fetch that came short ends nothing. The listing names a resource the
/// vault holds at a new revision, and the connector hands no text of it over: the event the vault holds under that
/// resource stands as it was (nothing proves that the new text no longer carries it), and the cursor does not move.
#[test]
fn an_event_under_a_resource_that_was_listed_again_and_not_handed_over_is_not_ended() {
    let (mut vault, account) = opened_with_a_synced_account();
    admit(&mut vault, account);
    synced_holds(&mut vault, &[(KEPT, "a")]);
    assert_eq!(pull(&mut vault, account).import.landed, 1);
    let short = vec![(format!("/sync/team-0001/{KEPT}.ics"), "\"etag-b\"".to_owned(), Vec::new())];
    let _: Far = owner(&mut vault, SET, &Far { login_refused: false, resources: short });
    let came_short = pull(&mut vault, account);
    assert_eq!((came_short.listed, came_short.fetched, came_short.import.cancelled), (1, 0, 0), "{came_short:?}");
    let stands = read(&mut vault, event_of(KEPT));
    assert!(stands.status == StatusSaid::Confirmed && stands.passports.len() == 1 && stands.passports[0].present, "{stands:?}");
}
