//! The claim line through the Gate, and what every pack owes on it.

use crate::{answer_of, elsewhere, home, owner, room, rows_of_the_pack, turn, turn_at, vault, who};
use pack_room_participation::forms::{AwaitedSeen, ClaimArgs, Claimed, OnceScope, ReleaseArgs, Released, Who, WhoArgs};
use pack_room_participation::verbs;
use proofs_host::refused;

fn claim(turn: &core_pack_api::rows::store::RowKey, agent: core_pack_api::base::fingerprint::Id) -> ClaimArgs {
    ClaimArgs { room: room(), thread: None, turn: turn.clone(), agent }
}

/// Installed and used with no step by hand, and the first half of sentence 2 (two agents answer one after the
/// other): the first agent takes the line of a turn and is answered the `once_for` its post must carry; the second
/// finds the line held, by name; the holder's second claim writes nothing; after the holder's release the second
/// takes the line at the next generation.
#[test]
fn an_agent_takes_the_line_of_a_turn_a_second_finds_it_held_and_takes_it_after_the_release() {
    let mut vault = vault();
    let (first, second) = (vault.let_in_agent("a first agent", Some(home())).person.0, vault.let_in_agent("a second agent", Some(home())).person.0);
    let turn = turn(&mut vault, "who can look at the pump");
    let claimed: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, first));
    assert_eq!((claimed.generation, claimed.once_for.scope), (1, OnceScope::All), "a turn that names nobody has one slot");
    assert_eq!(claimed.once_for.turn.to_stored().as_slice(), &turn.key[..33], "the slot is the turn's");

    let held = refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, second)));
    assert_eq!(held.word.as_str(), "room.line_held");
    assert!(held.why.ends_with(&first.to_hex()), "the refusal names the holder: {}", held.why);
    let again: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, first));
    assert_eq!(again, claimed, "the holder's second claim answers the same");
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, vec![AwaitedSeen { turn: claimed.once_for.turn, holder: Some(first) }]);
    // An answer names a holder only to a reader whose view shows that agent's own row. A member of the room's
    // place holds the read, and is not shown an agent's row (it stands at the vault's place): no answer names the
    // agent to them, as none names an erased agent.
    let member = vault.let_in("a member of the room's place", Some(home()));
    let told: Who = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::WHO, &WhoArgs { room: room(), thread: None, turns: vec![turn.clone()] }, home()), &verbs::WHO).0);
    assert_eq!(told.awaiting, Vec::new(), "a reader who is not shown the agent's row is told no holder");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1, "one claim row: the refused claim and the second claim wrote none");

    let stranger = refused(answer_of(&mut vault, verbs::RELEASE, &ReleaseArgs { room: room(), thread: None, turn: turn.clone(), agent: second, generation: 1 }));
    assert_eq!(stranger.word.as_str(), "room.slot_scope", "nobody frees another agent's claim");
    let released: Released = owner(&mut vault, verbs::RELEASE, &ReleaseArgs { room: room(), thread: None, turn: turn.clone(), agent: first, generation: 1 });
    assert_eq!(released.generation, 1);
    let next: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, second));
    assert_eq!(next.generation, 2, "silence is a valid end: the line is free, and the next claim is a new generation");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 3, "rows are never changed: a claim, the row that frees it, a claim");
}

/// Sentence 4, its second half: after a close, a reopen and a tick no claim comes back held. And what every pack
/// owes: the same result once after a close, a reopen and a tick.
#[test]
fn after_a_close_a_reopen_and_a_tick_no_released_claim_comes_back_held_and_a_held_one_stays_held_once() {
    let mut vault = vault();
    let (first, second) = (vault.let_in_agent("a first agent", Some(home())).person.0, vault.let_in_agent("a second agent", Some(home())).person.0);
    let (freed, kept) = (turn(&mut vault, "a turn whose line is freed"), turn(&mut vault, "a turn whose line stays held"));
    let _: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&freed, first));
    let _: Released = owner(&mut vault, verbs::RELEASE, &ReleaseArgs { room: room(), thread: None, turn: freed.clone(), agent: first, generation: 1 });
    let held: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&kept, first));
    let before = rows_of_the_pack(&mut vault);

    vault.reopen();
    vault.ticks(2);
    assert_eq!(rows_of_the_pack(&mut vault), before, "the reopen and the tick wrote no row and dropped none");
    assert_eq!(who(&mut vault, &[freed.clone(), kept.clone()]).awaiting, vec![AwaitedSeen { turn: held.once_for.turn, holder: Some(first) }], "the freed line is free; the held one is held by the same agent");
    let taken: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&freed, second));
    assert_eq!(taken.generation, 2, "the freed line is taken by another agent");
    assert_eq!(refused(answer_of(&mut vault, verbs::CLAIM, &claim(&kept, second))).word.as_str(), "room.line_held");
}

/// What every pack owes: a second reader who must not see does not see. A person with no power is refused in the
/// room's own place; a member of another place, who holds the power there, is told nothing of this room's line, and
/// may not ask in this place; a claim on a turn the caller is not shown is refused as a turn that is not there.
#[test]
fn a_reader_with_no_power_is_refused_and_a_member_of_another_place_is_told_nothing_of_this_rooms_line() {
    let mut vault = vault();
    let agent = vault.let_in_agent("an agent", Some(home())).person.0;
    let turn = turn(&mut vault, "who can look at the pump");
    let claimed: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, agent));
    let asked = WhoArgs { room: room(), thread: None, turns: vec![turn.clone()] };
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting.len(), 1, "the Owner is told the line: there is something to hide");

    let no_power = vault.let_in("a person with no Grant", None);
    refused(vault.call_as(&no_power.key, verbs::WHO, &asked, home()));
    let outsider = vault.let_in("a member of another place", Some(elsewhere()));
    refused(vault.call_as(&outsider.key, verbs::WHO, &asked, home()));
    let told: Who = proofs_host::decode(&proofs_host::done(vault.call_as(&outsider.key, verbs::WHO, &asked, elsewhere()), &verbs::WHO).0);
    assert_eq!((told.awaiting, told.cards), (Vec::new(), Vec::new()), "with the power, in another place: nothing of this room");

    // A turn that stands in another place is not shown to an act at the room's place: no claim is written on it.
    let far = turn_at(&mut vault, "a turn in another place", elsewhere());
    assert_eq!(refused(answer_of(&mut vault, verbs::CLAIM, &claim(&far, agent))).word.as_str(), "room.not_in_thread");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1);
    let _ = claimed;
}

/// Sentence 8, its first half, with the pack's body switched off: erasing the row a claim is written from (where a
/// turn of `talk` will stand, a note stands) erases its claim rows, and the claims of another turn stand.
#[test]
fn erasing_a_turn_erases_its_claim_rows_with_the_packs_body_switched_off() {
    let mut vault = vault();
    let agent = vault.let_in_agent("an agent", Some(home())).person.0;
    let (erased, kept) = (turn(&mut vault, "a turn that is erased"), turn(&mut vault, "a turn that stays"));
    for turn in [&erased, &kept] {
        let _: Claimed = owner(&mut vault, verbs::CLAIM, &claim(turn, agent));
    }
    let _: Released = owner(&mut vault, verbs::RELEASE, &ReleaseArgs { room: room(), thread: None, turn: erased.clone(), agent, generation: 1 });
    let under = |vault: &mut proofs_host::Vault, turn: &core_pack_api::rows::store::RowKey| {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_room_participation::kinds::CLAIM && key.key.starts_with(&turn.key[..33])).count();
        vault.reopen();
        rows
    };
    assert_eq!((under(&mut vault, &erased), under(&mut vault, &kept)), (2, 1), "before the erase: a claim and its release, and a claim");

    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_room_participation::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&erased, home());
    assert_eq!((under(&mut vault, &erased), under(&mut vault, &kept)), (0, 1), "the erased turn's claim rows are gone; the other turn's claim stands");
}

/// A check that refuses names the Setting that would let the act through: with `room.posture` at `silent` an agent
/// takes no line, the refusal names the key, and no claim is written; back at `chime` the same claim is taken.
#[test]
fn an_agent_whose_posture_is_silent_takes_no_line_and_the_refusal_names_the_key() {
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    use pack_room_participation::keys;
    let mut vault = vault();
    let agent = vault.let_in_agent("an agent", Some(home())).person.0;
    let turn = turn(&mut vault, "who can look at the pump");
    proofs_host::done(vault.set(None, keys::POSTURE, Value::Name(Name::new("silent"))), &Name::new("setting.set"));
    let held_back = refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, agent)));
    assert_eq!(held_back.word.as_str(), "room.posture_holds");
    assert!(held_back.why.contains(keys::POSTURE.as_str()), "the refusal names the key: {}", held_back.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 0, "no claim was written");
    proofs_host::done(vault.set(None, keys::POSTURE, Value::Name(Name::new("chime"))), &Name::new("setting.set"));
    let claimed: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, agent));
    assert_eq!(claimed.generation, 1);
}

/// The old claim scrub, as far as a read can keep it: after an agent's erase no ANSWER names it. Before the erase
/// `room.who` and the refusal of a second claim name the holder of the line; after it the turn's line is still
/// held (nobody may take it over before the roster's read says who stands there), and neither answer names the
/// erased agent. NOT PASSED with need ROOM-N1: the stored claim row of the standing turn still holds the id.
#[test]
fn after_an_agents_erase_no_answer_names_it_as_the_holder_of_a_line() {
    let mut vault = vault();
    let (erased, second) = (vault.let_in_agent("an agent that is erased", Some(home())).person.0, vault.let_in_agent("a second agent", Some(home())).person.0);
    let turn = turn(&mut vault, "who can look at the pump");
    let claimed: Claimed = owner(&mut vault, verbs::CLAIM, &claim(&turn, erased));
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, vec![AwaitedSeen { turn: claimed.once_for.turn, holder: Some(erased) }], "before the erase the holder is named");
    assert!(refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, second))).why.ends_with(&erased.to_hex()));

    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, erased), core_vault::log::log_place());
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, Vec::new(), "no answer of room.who names the erased agent");
    let held = refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, second)));
    assert_eq!(held.word.as_str(), "room.line_held", "the line is still held: only the roster's read may say that its holder is gone");
    assert!(!held.why.contains(&erased.to_hex()), "the refusal names no erased agent: {}", held.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1, "the claim row of the standing turn stays (need ROOM-N1)");
}
