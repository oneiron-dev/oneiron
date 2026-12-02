//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::CallAnswer;
use pack_calendar::forms::{EventRef, OccurrencesQuery};
use pack_calendar::{PACK, verbs, words};
use proofs_host::refused;

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    assert_eq!(read(&mut vault, event).uid, STANDUP_UID);
    assert_eq!(occurrences(&mut vault, BERLIN).items.len(), 5, "five Mondays in March 2026");
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = opened();
    let (master, _, _) = standup_with_one_exception_and_one_cancelled_occurrence(&mut vault);
    let (seen, found, spans) = (read(&mut vault, master), occurrences(&mut vault, BERLIN), busy(&mut vault, BERLIN));
    let (events, claims) = (stored_events(&mut vault), stored_claims(&mut vault));
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!((read(&mut vault, master), occurrences(&mut vault, BERLIN), busy(&mut vault, BERLIN)), (seen, found, spans));
    assert_eq!((stored_events(&mut vault), stored_claims(&mut vault)), (events, claims), "a reopen and a tick wrote no event and no claim again");
}

#[test]
fn a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    // Without the power, in the same place.
    let stranger = vault.let_in("an outside reader", None);
    let answer = vault.call_as(&stranger.key, verbs::READ, &EventRef { event }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "no power, no read: {answer:?}");
    // With the power, in another place: the event reads as none, and no window holds it.
    let member = vault.let_in("a member of another place", Some(elsewhere()));
    let answer = vault.call_as(&member.key, verbs::READ, &EventRef { event }, elsewhere());
    assert_eq!(refused(answer).word, words::NO_SUCH_EVENT);
    let window = OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor: None };
    let found: pack_calendar::forms::Occurrences = done_as(vault.call_as(&member.key, verbs::OCCURRENCES, &window, elsewhere()));
    assert!(found.items.is_empty(), "a member of another place sees no occurrence: {found:?}");
    let answer = vault.call_as(&member.key, verbs::READ, &EventRef { event }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "a member of another place has no power at the calendar's place: {answer:?}");
    // The door is open for the owner.
    assert_eq!(read(&mut vault, event).uid, STANDUP_UID);
}

/// The non-disclosure of sentence 7 on an IMPORTED event with its passport, by what MEMORY'S OWN reads give: a
/// member of another place is given no row of the event, of its claims or of its passport, and a person with no
/// Grant is refused. (The release to a contact is not built: need G36.)
#[test]
fn memorys_own_reads_give_a_member_of_another_place_no_row_of_an_imported_event_and_none_of_its_passport() {
    use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND, READ_ROW, SeenRow};
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &["kept-0001@example.com"]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let event = entity_key(event_of("kept-0001@example.com"));
    let of_kind = |kind: &core_pack_api::base::register::Name| KindSelection { kind: kind.clone(), limit: 0 };
    let owners: Vec<SeenRow> = done_as(vault.owner_answer(READ_BY_KIND, &of_kind(&pack_calendar::kinds::PASSPORT), home()));
    assert_eq!(owners.len(), 1, "the Owner's own read gives the passport: the rows are there to be seen");
    // Refused, or an answer that holds nothing: either way no row is disclosed.
    let nothing = |answer: CallAnswer| match answer {
        CallAnswer::Refused { .. } => true,
        CallAnswer::Done { output, .. } => proofs_host::decode::<Vec<SeenRow>>(&output).is_empty(),
        CallAnswer::Held { .. } => false,
    };
    let member = vault.let_in("a member of another place", Some(elsewhere()));
    for kind in pack_calendar::kinds::CLAIMS.iter().chain([&pack_calendar::kinds::EVENT]) {
        for place in [elsewhere(), home()] {
            assert!(nothing(vault.call_as(&member.key, READ_BY_KIND, &of_kind(kind), place)), "{kind} at {place:?}");
        }
    }
    let by_key = |answer: CallAnswer| match answer {
        CallAnswer::Refused { .. } => true,
        CallAnswer::Done { output, .. } => proofs_host::decode::<Option<SeenRow>>(&output).is_none(),
        CallAnswer::Held { .. } => false,
    };
    assert!(by_key(vault.call_as(&member.key, READ_ROW, &event, elsewhere())) && by_key(vault.call_as(&member.key, READ_ROW, &event, home())), "the event's row by its key");
    // The kept calendar text is a row of the pack's own table that is read by the readers of its sources, and its
    // one source is its event: Memory's move wrote its lineage. The member, who is not shown the event, is given
    // nothing of that kind by the core's own read.
    let kept = pack_calendar::kinds::SOURCE_TEXT;
    assert_eq!(pack_calendar::declaration().kinds.iter().find(|kind| kind.name == kept).map(|kind| kind.readers.clone()), Some(core_pack_api::rows::store::ReaderRule::ReadersOfSources), "its kind is read by the readers of its sources");
    let system = core_pack_api::base::fingerprint::Id::of(pack_calendar::purposes::TEXT, &[TEAM.as_bytes()]).to_hex();
    let text_key = [event_of("kept-0001@example.com").to_stored().as_slice(), b"/text/", system.as_bytes()].concat();
    let rows = stored(&mut vault);
    assert!(rows.iter().any(|(key, row)| key.table == kept && key.key == text_key && row.kind == kept), "the admitted revision's kept text is stored");
    assert!(rows.iter().any(|(key, row)| key.table.as_str() == "memory.lineage" && proofs_host::holds(&key.key, &text_key) && proofs_host::holds(&row.body, &event.key)), "its lineage row names the event as its source");
    for place in [elsewhere(), home()] {
        assert!(nothing(vault.call_as(&member.key, READ_BY_KIND, &of_kind(&kept), place)), "the kept text at {place:?}");
    }
    let stranger = vault.let_in("an outside reader", None);
    assert!(matches!(vault.call_as(&stranger.key, READ_ROW, &event, home()), CallAnswer::Refused { .. }), "no Grant, no read");
    assert!(matches!(vault.call_as(&stranger.key, READ_BY_KIND, &of_kind(&pack_calendar::kinds::PASSPORT), home()), CallAnswer::Refused { .. }));
}

#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    for words in [&b"weekly stand-up"[..], b"what each of us does this week", STANDUP_UID.as_bytes(), WEEKLY_ON_MONDAY.as_bytes(), BERLIN.as_bytes()] {
        assert!(!vault.tables_holding(words).is_empty(), "first, {:?} is stored", String::from_utf8_lossy(words));
        vault.reopen();
    }
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&entity_key(event), home());
    for words in [&b"weekly stand-up"[..], b"what each of us does this week", STANDUP_UID.as_bytes(), WEEKLY_ON_MONDAY.as_bytes(), BERLIN.as_bytes()] {
        let left = vault.tables_holding(words);
        assert!(left.is_empty(), "nothing of the event is left, but {:?} is in {left:?}", String::from_utf8_lossy(words));
        vault.reopen();
    }
    let rows: Vec<_> = vault.tables_holding(&event.to_stored()).into_iter().filter(|table| table.starts_with("calendar.") || table.starts_with("memory.claim") || table.starts_with("memory.entity") || table.starts_with("memory.lineage")).collect();
    assert!(rows.is_empty(), "no row of the event, no claim about it and no lineage row is left: {rows:?}");
}

/// The same for an imported event and its kept calendar text: with the body switched off, the event's erase takes
/// the text's row (a row of the pack's own table, written from the event) and the large bytes it uses.
#[test]
fn an_erase_reaches_an_imported_events_kept_text_and_its_large_bytes_with_the_body_switched_off() {
    let mut vault = opened();
    import(&mut vault, team_file(0, "quarterly review"), false);
    settle(&mut vault, true);
    let words = b"bring the figures of the quarter";
    let held = vault.tables_holding(words);
    vault.reopen();
    assert!(held.iter().any(|table| table.starts_with("calendar.source_text")), "first, the words stand in the kept text's row: {held:?}");
    let large = vault.large_bytes_holding(words);
    vault.reopen();
    assert!(!large.is_empty(), "and in its large bytes");
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&entity_key(event_of(REVIEW_UID)), home());
    let left = vault.tables_holding(words);
    vault.reopen();
    assert!(left.is_empty(), "no stored row holds the words: {left:?}");
    let left = vault.large_bytes_holding(words);
    vault.reopen();
    assert!(left.is_empty(), "no large bytes hold the words: {left:?}");
}

/// The pull armed by the attach fires as the pack's own act, with no step by hand.
#[test]
fn the_pull_armed_for_an_attached_account_fires_as_the_packs_own_act_and_lands_what_the_calendar_holds() {
    let (mut vault, _account) = opened_with_an_account();
    far_holds(&mut vault, false, &["armed-0001@example.com"]);
    let report = vault.tick_after(901_000);
    let own = |receipt: &&core_gate::types::Receipt| receipt.verb == verbs::PULL && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack;
    let fired: Vec<_> = report.receipts.iter().filter(own).map(|receipt| receipt.end).collect();
    assert_eq!(fired, vec![core_gate::types::ReceiptEnd::Applied], "the armed pull fired once and was applied: {report:?}");
    let waiting = read(&mut vault, event_of("armed-0001@example.com"));
    assert!(waiting.proposed && waiting.passports.len() == 1, "what the pack's own job brought waits for the review: {waiting:?}");
    assert_eq!(settle_system(&mut vault, TEAM).events, 1);
    assert_eq!(read(&mut vault, event_of("armed-0001@example.com")).summary, "event armed-0001@example.com");
}

/// The cases of an account kept from the old code: a configuration does not change under an attached account, a
/// second account does not take a system another imports under, and a detach is a state of the row: the row
/// stays and says detached, the events stay, and an attach after it is the same row attached again.
#[test]
fn an_attached_accounts_configuration_does_not_change_its_system_is_not_taken_twice_and_a_detach_is_a_state_of_its_row() {
    use pack_calendar::forms::{AccountArgs, AccountRef, AccountRow, AccountSeen};
    let (mut vault, account) = opened_with_an_account();
    far_holds(&mut vault, false, &["stays-0001@example.com"]);
    pull(&mut vault, account);
    settle_system(&mut vault, TEAM);
    let same = AccountArgs { connector: crate::wire_filler::FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None };
    let changed = vault.owner_answer(verbs::ACCOUNT_ATTACH, &AccountArgs { calendar: "/calendars/another-0001/".to_owned(), ..same.clone() }, home());
    assert_eq!(refused(changed).word, words::ACCOUNT_EXISTS);
    let taken = vault.owner_answer(verbs::ACCOUNT_ATTACH, &AccountArgs { connector: core_pack_api::base::register::Name::new("anotherconnector"), ..same.clone() }, home());
    assert_eq!(refused(taken).word, words::SYSTEM_TAKEN);
    let detached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_DETACH, &AccountRef { account });
    assert!(!detached.attached);
    let rows = |vault: &mut proofs_host::Vault| -> Vec<AccountRow> { stored(vault).into_iter().filter(|(key, _)| key.table == pack_calendar::kinds::ACCOUNT).filter_map(|(_, row)| row.read_in_form().ok()).collect() };
    let left = rows(&mut vault);
    assert!(left.len() == 1 && !left[0].attached && left[0].cursor.is_none(), "the row stays and says detached: {left:?}");
    assert_eq!(read(&mut vault, event_of("stays-0001@example.com")).passports.len(), 1, "its events stay, with their passports");
    assert_eq!(refused(vault.owner_answer(verbs::PULL, &AccountRef { account }, home())).word, words::NO_SUCH_ACCOUNT, "a pull of a detached account does nothing");
    let again: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &same);
    assert_eq!((again.account, again.attached), (account, true), "an attach after the detach is the same row again");
    let now = rows(&mut vault);
    assert!(now.len() == 1 && now[0].attached, "{now:?}");
    assert_eq!(pull(&mut vault, account).listed, 1, "and it is pulled again");
}

/// The rules of the old typed creation of an event, each kept as a refusal that writes nothing: a name that is
/// empty, an event found in talk with no evidence or with a recurrence, an event made by hand that names
/// evidence, an imported event made by a put, and a time that ends before it starts.
#[test]
fn a_put_keeps_the_rules_of_its_origin_and_refuses_an_empty_name_and_a_reversed_time() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use pack_calendar::forms::{EventPut, OriginSaid};
    let mut vault = opened();
    let some_record = Id::of(Purpose::new("calendar.door_test"), &[b"a record that is not there"]);
    let lunch = || timed("rules-0001@example.com", "lunch", clock(2026, 3, 9, 12, 0), clock(2026, 3, 9, 13, 0));
    let refused_puts = [
        EventPut { summary: "  ".into(), ..lunch() },
        EventPut { origin: Some(OriginSaid::Dreamer), ..lunch() },
        EventPut { origin: Some(OriginSaid::Dreamer), evidence: vec![some_record], rrule: Some(WEEKLY_ON_MONDAY.into()), ..lunch() },
        EventPut { evidence: vec![some_record], ..lunch() },
        EventPut { origin: Some(OriginSaid::Imported), ..lunch() },
        EventPut { end: Some(clock(2026, 3, 9, 11, 0)), ..lunch() },
        EventPut { zone: Some("Europe/Atlantis".into()), ..lunch() },
        EventPut { zone: None, ..lunch() },
    ];
    for event in &refused_puts {
        assert_eq!(refused(vault.owner_answer(verbs::EVENT_PUT, event, home())).word, words::BAD_VALUE, "{event:?}");
    }
    assert_eq!(stored_events(&mut vault), 0, "a refused put makes no event");
    assert!(put(&mut vault, &lunch()).created);
}

/// What a person stated is replaced only by a person's act: an agent's put over an event a person wrote is refused
/// whole, also after its person confirmed the agent's call, and the event stands as the person wrote it.
#[test]
fn an_agents_put_over_an_event_a_person_wrote_is_refused_and_the_event_stands() {
    use pack_calendar::forms::EventPut;
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    let before = read(&mut vault, event);
    let scout = vault.let_in_agent("scout", Some(home()));
    let moved = EventPut { summary: "moved by an agent".into(), start: clock(2026, 3, 2, 15, 0), end: Some(clock(2026, 3, 2, 15, 30)), ..standup() };
    let word = match vault.call_as(&scout.key, verbs::EVENT_PUT, &moved, home()) {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        // An agent's write is held for a person's confirm: the body runs after the yes, and refuses.
        _held => vault.confirm_every_open_ask().1.first().map(|refusal| refusal.word.clone()).expect("the confirmed act was refused"),
    };
    assert_eq!(word, words::PERSONS_WORD);
    assert_eq!(read(&mut vault, event), before, "nothing of the agent's put landed");
    assert_eq!(occurrences(&mut vault, BERLIN).items[0].start.wall, clock(2026, 3, 2, 9, 0));
}

/// The rules of the old import kept as doors: the event is cancelled by absence only when every inbound source
/// that carries it reports absence; an absence replaces no cancel of another basis and a live revision ends an
/// absence's cancel and no other (never "confirmed" over an organiser's or an owner's cancel); one value out of
/// bounds in any event refuses the whole text and leaves nothing behind.
#[test]
fn an_absence_is_the_weakest_evidence_and_one_bad_value_refuses_the_whole_text() {
    use pack_calendar::forms::{EventPutOutput, EventRef, ImportArgs, ImportOutput, StatusBasis, StatusSaid};
    let (mut vault, account) = opened_with_an_account();
    let (two, own) = ("two-sources-0001@example.com", "owner-cancelled-0001@example.com");
    let text = |uid: &str, extra: &str| format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//rules//EN\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nDTEND:20260312T100000Z\r\nSUMMARY:event {uid}\r\n{extra}END:VEVENT\r\nEND:VCALENDAR\r\n").into_bytes();
    // A whole view is the pull of the attached account (a file never says one): what the far calendar holds, then
    // the pull, then the Owner's answer for what it brought.
    let whole = |vault: &mut proofs_host::Vault, uids: &[&str]| -> ImportOutput {
        far_holds(vault, false, uids);
        let pulled = pull(vault, account);
        settle_system(vault, TEAM);
        pulled.import
    };
    let other = "file:other-0001.ics";
    whole(&mut vault, &[two, own]);
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: other.to_owned(), text: text(two, ""), whole_view: false });
    settle_as(&mut vault, other, true);
    assert_eq!(read(&mut vault, event_of(two)).passports.len(), 2, "one event, known by two systems");

    // The Owner cancels one event; then a whole view of the account carries neither.
    let _: EventPutOutput = owner(&mut vault, verbs::EVENT_CANCEL, &EventRef { event: event_of(own) });
    let swept = whole(&mut vault, &[]);
    assert_eq!(swept.cancelled, 0, "neither is cancelled by this absence: {swept:?}");
    let carried = read(&mut vault, event_of(two));
    assert_eq!(carried.status, StatusSaid::Confirmed, "another source still carries it");
    assert_eq!(carried.passports.iter().map(|passport| (passport.system.as_str(), passport.present)).collect::<Vec<_>>().len(), 2);
    assert!(carried.passports.iter().any(|passport| passport.system == TEAM && !passport.present) && carried.passports.iter().any(|passport| passport.system == other && passport.present), "only the omitting system's passport flipped: {carried:?}");
    let owners = read(&mut vault, event_of(own));
    assert_eq!((owners.status, owners.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::Owner)), "the absence did not replace the owner's cancel");
    // Seen again: live for the system, and the owner's cancel stands.
    whole(&mut vault, &[own]);
    let owners = read(&mut vault, event_of(own));
    assert_eq!((owners.status, owners.status_basis, owners.passports[0].present), (StatusSaid::Cancelled, Some(StatusBasis::Owner), true));

    // The organiser's cancel in the text, then a later live revision: the cancel stands (never "confirmed").
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: other.to_owned(), text: text(two, "SEQUENCE:1\r\nSTATUS:CANCELLED\r\n"), whole_view: false });
    settle_as(&mut vault, other, true);
    let said = read(&mut vault, event_of(two));
    assert_eq!((said.status, said.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedCancel)));
    let _: ImportOutput = owner(&mut vault, verbs::IMPORT, &ImportArgs { system: other.to_owned(), text: text(two, "SEQUENCE:2\r\n"), whole_view: false });
    settle_as(&mut vault, other, true);
    let later = read(&mut vault, event_of(two));
    assert_eq!((later.status, later.status_basis), (StatusSaid::Cancelled, Some(StatusBasis::ImportedCancel)), "a later live revision does not end the organiser's cancel");

    // One value out of bounds (a rule of more than 2,048 bytes) in the second event refuses the whole text.
    let events = stored_events(&mut vault);
    let good = "BEGIN:VEVENT\r\nUID:good-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nSUMMARY:good\r\nEND:VEVENT\r\n";
    let bad = format!("BEGIN:VEVENT\r\nUID:bad-0001@example.com\r\nDTSTAMP:20260301T000000Z\r\nDTSTART:20260312T090000Z\r\nRRULE:FREQ=DAILY;BYHOUR=9{}\r\nSUMMARY:bad\r\nEND:VEVENT\r\n", ",9".repeat(1_100));
    let mixed = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//rules//EN\r\n{good}{bad}END:VCALENDAR\r\n").into_bytes();
    let answer = vault.owner_answer(verbs::IMPORT, &ImportArgs { system: FILE.to_owned(), text: mixed, whole_view: false }, home());
    assert_eq!(refused(answer).word, words::BAD_VALUE, "the text is refused whole by the value's own bound");
    assert_eq!(stored_events(&mut vault), events, "nothing of the refused text was left behind, also not its good event");
}
