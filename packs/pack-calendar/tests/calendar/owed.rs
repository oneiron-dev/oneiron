//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::CallAnswer;
use pack_calendar::forms::{EventRef, OccurrencesQuery};
use pack_calendar::{verbs, words};
use proofs_host::refused;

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
