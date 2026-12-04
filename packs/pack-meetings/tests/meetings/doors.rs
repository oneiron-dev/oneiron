//! The doors that refuse: a job's verb called by hand, and the core's generic verbs on the pack's claims.

use super::*;

/// A job's verb called by anyone but the pack's own firing is refused FIRST, by one word, before any lookup: the
/// Owner's call by hand of either job is refused alike for a watched meeting's key and for a key of no watch.
#[test]
fn a_call_by_hand_of_the_jobs_is_refused_alike_for_a_watched_key_and_for_none() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-hand", 2 * HOUR, &["ada@example.com"]);
    vault.tick_after(10 * MINUTE * 1_000);
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    let none = RowKey::new(kinds::WATCH, [Id::of(TEST, &[b"no event"]).to_stored().as_slice(), b"/watch"].concat());
    for job in [jobs::OUTCOME_ASK, jobs::BRIEF_DELIVER] {
        for at in [&key, &none] {
            assert_eq!(refused(vault.owner_answer(job.clone(), at, home())).word, words::JOB_ONLY, "{job} by hand");
        }
    }
    let watch = watch_of(&mut vault, event).expect("watched");
    assert_eq!((watch.asks, watch.brief), (0, None), "nothing was counted or delivered");
}

/// HIGH 1 of the second reading, a door since CLAIM-KIND-DOOR landed: a member who holds `memory.write` at the
/// event's place tries, through Memory's generic `memory.state_claim`, a `meetings.opt_in` and `meetings.outcome`
/// claims whose values say they are the Owner's or the machine's: the core refuses each `gate.row_of_a_packs_kind`,
/// the event is no meeting, nothing is armed, no head is made and the ask goes as before.
#[test]
fn a_claim_a_member_states_through_memorys_generic_door_changes_no_head_arm_or_ask() {
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use core_pack_api::rows::scope::{Window, level};
    let mut vault = stand_in_vault(); // the real pack has no verb that states a confirmed status by hand (`calendar.example_confirmed`)
    let owner = owner_hex(&mut vault);
    let lone = put_event(&mut vault, "uid-forged-opt-in", 2 * HOUR, &[owner.as_str()]);
    let event = meeting(&mut vault, "uid-forged-answer", MINUTE, &["ada@example.com"]);
    let member = vault.let_in("member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[core_pack_api::decls::grant::powers::WORK], core_grant::Reach::At(home()));
    let forged = |subject: Id, kind: core_pack_api::base::register::Name, value: String, origin: &str, written_from: Vec<RowKey>| StateClaimInput {
        kind: kind.clone(),
        subject: EntityId(subject),
        predicate: kind,
        value,
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from,
        origin: origin.as_bytes().to_vec(),
    };
    let framed = |input: &StateClaimInput| core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(input).expect("plain data"), ..core_pack_api::ActInput::default() };
    let opt_in = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(lone, kinds::OPT_IN, "on".into(), "forged-opt-in", Vec::new())), home());
    assert_eq!(refused(opt_in).word.as_str(), PACKS_KIND, "the core's door refuses the member's opt-in");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: lone }, home());
    assert!(!seen.meeting, "a member's opt-in makes no meeting: {seen:?}");
    let _: pack_meetings::forms::Watched = vault.owner(verbs::WATCH, &EventRef { event: lone }, home());
    assert!(watch_of(&mut vault, lone).is_none(), "and arms no watch");
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    let held = pack_meetings::forms::OutcomeValue { outcome: Outcome::Held, basis: pack_meetings::forms::Basis::OwnerAttested, recorded_at: vault.now() / 1_000 };
    let answer = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(event, kinds::OUTCOME, held.encode(), "forged-answer", Vec::new())), home());
    assert_eq!(refused(answer).word.as_str(), PACKS_KIND, "the core's door refuses the member's answer");
    // The machine's basis forged (HIGH 2 of the third reading): held, and a cancel before the start, each citing the
    // event's believed CONFIRMED status in the Owner's hand.
    let _: EventPutOutput = vault.owner(calendar_stand_in::CONFIRMED, &EventRef { event }, home());
    let confirmed = status_claim(&mut vault, event);
    for (outcome, origin) in [(Outcome::Held, "forged-machine-held"), (Outcome::CancelledPreStart, "forged-machine-cancel")] {
        let value = pack_meetings::forms::OutcomeValue { outcome, basis: pack_meetings::forms::Basis::Machine, recorded_at: vault.now() / 1_000 };
        let machine = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(event, kinds::OUTCOME, value.encode(), origin, vec![confirmed.clone()])), home());
        assert_eq!(refused(machine).word.as_str(), PACKS_KIND, "the core's door refuses the member's machine claim");
    }
    let mut receipts = vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "no forged answer or machine claim stops the ask");
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!((read.head, read.head_claim), (Outcome::Unknown, None), "and is no head");
}

/// The hearing's id cannot be taken by the core's verbs (the second reading of meetings-5, HIGH at body/jobs.rs 268;
/// a door since CLAIM-KIND-DOOR landed): a member with `memory.write` tries, through Memory's generic
/// `memory.state_claim`, a claim at the id the hearing will state for calendar's cancel (the same subject, kind and
/// origin): the core refuses it `gate.row_of_a_packs_kind`. The hearing then states the cancel, its claim is the head,
/// and the Owner's own `memory.archive` of that claim is refused with the same word: no row at the hearing's id can
/// be made unseen by a person through the core's verbs, and the head stays.
#[test]
fn the_core_refuses_a_claim_at_the_hearings_id_and_an_archive_of_the_hearings_claim() {
    use core_gate::core_body::part_a::memory::{ARCHIVE, STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use core_pack_api::rows::scope::{Window, level};
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-squatted", 2 * HOUR, &["ada@example.com"]);
    let member = vault.let_in("member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[core_pack_api::decls::grant::powers::WORK], core_grant::Reach::At(home()));
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    let status = status_claim(&mut vault, event);
    let value = pack_meetings::forms::OutcomeValue { outcome: Outcome::Held, basis: pack_meetings::forms::Basis::Machine, recorded_at: vault.now() / 1_000 };
    let squat = StateClaimInput {
        kind: kinds::OUTCOME,
        subject: EntityId(event),
        predicate: kinds::OUTCOME,
        value: value.encode(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![status.clone()],
        origin: [b"evidence/".as_slice(), event.to_stored().as_slice(), status.key.as_slice()].concat(),
    };
    let framed = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&squat).expect("plain data"), ..core_pack_api::ActInput::default() };
    assert_eq!(refused(vault.call(Some(member.key.clone()), STATE_CLAIM, framed, home())).word.as_str(), PACKS_KIND, "the core's door refuses the member's claim");
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the hearing is not refused: {refusals:?}");
    assert!(receipts.iter().any(|r| r.verb == jobs::HEARD && r.end == ReceiptEnd::Applied), "the hearing ends done");
    let outcomes = rows_of_kind(&mut vault, &kinds::OUTCOME);
    assert_eq!(outcomes.len(), 1, "the hearing states the cancel: {outcomes:?}");
    let (claim, row) = outcomes.into_iter().next().expect("one");
    assert_eq!(row.read::<ClaimBody>().and_then(|c| pack_meetings::forms::OutcomeValue::decode(&c.value)).map(|v| v.outcome), Some(Outcome::CancelledPreStart), "the hearing's own value, not the member's");
    let archive = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..core_pack_api::ActInput::default() };
    // MEET-N1 for a calendar account nobody admitted: the hearing's claim lands proposed and is not yet the head.
    let before: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(refused(vault.call(None, ARCHIVE, archive, home())).word.as_str(), PACKS_KIND, "the core's door refuses the Owner's archive");
    let after: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(after, before, "the head stays");
    assert_eq!(rows_of_kind(&mut vault, &kinds::OUTCOME), vec![(claim, row)], "the hearing's claim stands as it was stated, not archived");
}
