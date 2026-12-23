//! The doors that refuse: a job's verb called by hand, and the core's generic verbs on the pack's claims.

use super::*;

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
    // Briefs for meetings alone: a watch of the event below would then be the forged opt-in's work.
    vault.put_setting(
        pack_meetings::keys::BRIEF_EXTERNAL_ONLY,
        core_pack_api::decls::setting::Value::Bool(true),
    );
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
