//! The claim line through the Gate, and what every pack owes on it.

use crate::{agent, answer_of, elsewhere, home, home_world, id_of, person, room, rows_of_the_pack, task_from, turn, turn_at, vault, who, write_as, write_as_at};
use pack_room_participation::forms::{AwaitedSeen, ClaimArgs, OfferPostArgs, ReleaseArgs, Who, WhoArgs};
use pack_room_participation::verbs;
use proofs_host::refused;

fn claim(turn: &core_pack_api::rows::store::RowKey, agent: core_pack_api::base::fingerprint::Id) -> ClaimArgs {
    ClaimArgs { room: room(), thread: None, turn: turn.clone(), agent }
}

fn release(turn: &core_pack_api::rows::store::RowKey, agent: core_pack_api::base::fingerprint::Id, generation: u64) -> ReleaseArgs {
    ReleaseArgs { room: room(), thread: None, turn: turn.clone(), agent, generation }
}

/// Installed and used with no step by hand, and the door of sentence 2 (two agents answer one after the other).
/// Each agent calls AS ITSELF: the first takes the line of a turn; the second finds it held; the holder's second
/// claim writes nothing. Nobody frees another agent's claim: the second agent, as itself, names the first agent's
/// live claim and is refused, and so is the Owner; the line stays held. Nobody takes the line in another's name.
/// After the holder's own release the second takes the line at the next generation. Each agent holds an open task
/// made from the turn: its ground to claim a turn that does not name it. NO ROW IS EVER CHANGED: a claim and a
/// release are each a new row, so the line of a turn grows by one row for each of them.
#[test]
fn an_agent_takes_the_line_of_a_turn_a_second_finds_it_held_cannot_free_it_and_takes_it_after_the_release() {
    let mut vault = vault();
    let (first, second) = (agent(&mut vault, "a first agent"), agent(&mut vault, "a second agent"));
    let turn = turn(&mut vault, "who can look at the pump");
    for holder in [&first, &second] {
        task_from(&mut vault, &turn, holder);
    }
    let held_by = |vault: &mut proofs_host::Vault, holder| assert_eq!(who(vault, std::slice::from_ref(&turn)).awaiting, vec![AwaitedSeen { turn: id_of(&turn), holder: Some(holder) }]);
    write_as(&mut vault, &first, verbs::CLAIM, &claim(&turn, first.person.0)).expect("the first agent takes the line as itself");
    held_by(&mut vault, first.person.0);

    let held = write_as(&mut vault, &second, verbs::CLAIM, &claim(&turn, second.person.0)).expect_err("the line is held");
    assert_eq!(held.word.as_str(), "room.line_held");
    write_as(&mut vault, &first, verbs::CLAIM, &claim(&turn, first.person.0)).expect("the holder's second claim is answered the same");
    // An answer names a holder only to a reader whose view shows that agent's own row. A member of the room's
    // place holds the read, and is not shown an agent's row (it stands at the vault's place): no answer names the
    // agent to them, as none names an erased agent.
    let member = vault.let_in("a member of the room's place", Some(home()));
    let told: Who = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::WHO, &WhoArgs { room: room(), thread: None, turns: vec![turn.clone()] }, home()), &verbs::WHO).0);
    assert_eq!(told.awaiting, Vec::new(), "a reader who is not shown the agent's row is told no holder");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1, "one claim row: the refused claim and the second claim wrote none");

    // Whose act it is, is proved and never named: a release or a claim that names another agent is refused.
    let by_another = write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, first.person.0, 1)).expect_err("a second agent frees no claim of the first");
    assert_eq!(by_another.word.as_str(), "room.not_the_actor", "{}", by_another.why);
    assert_eq!(refused(answer_of(&mut vault, verbs::RELEASE, &release(&turn, first.person.0, 1))).word.as_str(), "room.not_the_actor", "nor does the Owner");
    assert_eq!(refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, second.person.0))).word.as_str(), "room.not_the_actor", "nobody takes the line in an agent's name");
    assert_eq!(write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, second.person.0, 1)).expect_err("it took no claim").word.as_str(), "room.slot_scope");
    held_by(&mut vault, first.person.0);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1, "the line stays held: no refused release wrote a row");

    write_as(&mut vault, &first, verbs::RELEASE, &release(&turn, first.person.0, 1)).expect("the holder frees its own claim");
    write_as(&mut vault, &second, verbs::CLAIM, &claim(&turn, second.person.0)).expect("silence is a valid end: the line is free");
    held_by(&mut vault, second.person.0);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 3, "rows are never changed: a claim, the row that frees it, a claim");
    write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, second.person.0, 2)).expect("the next claim was a new generation, the second");
    write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, second.person.0, 2)).expect("a second release is answered the same");
    assert_eq!(write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, second.person.0, 1)).expect_err("the first agent's generation").word.as_str(), "room.slot_scope");
    write_as(&mut vault, &second, verbs::CLAIM, &claim(&turn, second.person.0)).expect("it takes the free line again");
    write_as(&mut vault, &second, verbs::RELEASE, &release(&turn, second.person.0, 3)).expect("at the third generation");
    write_as(&mut vault, &first, verbs::CLAIM, &claim(&turn, first.person.0)).expect("and the first again");
    held_by(&mut vault, first.person.0);
    write_as(&mut vault, &first, verbs::RELEASE, &release(&turn, first.person.0, 4)).expect("at the fourth generation");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 8, "one new row for each claim and each release: four generations taken and freed, and the repeated release wrote none");
}

/// A claim reads no row out of the cut that judged it, and writes over none. An agent takes and frees the line of
/// a turn with its frame at the world: its two rows stand there. Called again with its frame at the PROJECT the
/// turn stands in, the claim is judged on the line cut to the project, which shows neither row; the row it would
/// write there (the first generation again) has a key that stands out of that cut, and a row is never written
/// again: the Gate refuses the write (`gate.outside_the_place`) and no row of the line changes. At the world the
/// line still reads free, and the agent's next claim there takes the SECOND generation: no generation goes back,
/// and the generation it was told is the one it frees.
#[test]
fn a_claim_judged_at_a_narrower_place_writes_over_no_row_out_of_its_cut_and_no_generation_goes_back() {
    use pack_tasks::forms::{CreateArgs, Created};
    let mut vault = vault();
    let beds = vault.start_project("beds", home_world());
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let turn = turn_at(&mut vault, "who waters the beds", beds);
    let _: Created = vault.owner(pack_tasks::verbs::CREATE, &CreateArgs { assignee: Some(agent), origin: Some(id_of(&turn)), ..CreateArgs::line("water the beds") }, beds);
    let line = |vault: &mut proofs_host::Vault| {
        let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_room_participation::kinds::CLAIM).collect();
        vault.reopen();
        rows
    };
    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect("the first generation, at the world");
    write_as(&mut vault, &resident, verbs::RELEASE, &release(&turn, agent, 1)).expect("freed at the world");
    let before = line(&mut vault);
    assert_eq!(before.len(), 2, "a claim and the row that frees it");

    let free = who(&mut vault, std::slice::from_ref(&turn)).awaiting;
    let narrower = write_as_at(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent), beds).expect_err("the key of the first generation stands: no row is written again");
    assert_eq!(narrower.word.as_str(), "gate.outside_the_place", "the Gate lets no act write over a row out of the place it was judged at: {}", narrower.why);
    assert_eq!(line(&mut vault), before, "no row of the line was changed or added");
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, free, "the line reads as it did: free");

    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect("at the world the line is free");
    write_as(&mut vault, &resident, verbs::RELEASE, &release(&turn, agent, 2)).expect("it took the second generation: none went back");
    assert_eq!(line(&mut vault).len(), 4, "two generations, each taken and freed, each a row of its own");

    // The frame at the project is no fault by itself: on a turn whose line holds no row out of the cut the same
    // agent takes the line there.
    let fresh = turn_at(&mut vault, "who weeds the beds", beds);
    let _: Created = vault.owner(pack_tasks::verbs::CREATE, &CreateArgs { assignee: Some(agent), origin: Some(id_of(&fresh)), ..CreateArgs::line("weed the beds") }, beds);
    write_as_at(&mut vault, &resident, verbs::CLAIM, &claim(&fresh, agent), beds).expect("a claim judged at the project, with no row out of its cut");
    assert_eq!(line(&mut vault).len(), 5);
}

/// On two machines nothing is written at the meeting, and both rows stay. Two people each take the free line of
/// one turn (it names nobody), each on a machine that has not heard of the other's claim: each machine holds one
/// row. After the exchange BOTH machines hold the same two rows, the two that were written and no third, and
/// both settle them to ONE holder by the pure rule over the set (of two claims of one generation the lower
/// agent): on each machine the holder's second claim is answered and writes nothing, and the other person finds
/// the line held.
#[test]
fn two_machines_each_take_one_free_line_both_rows_stay_at_the_meeting_and_both_read_the_same_holder() {
    let mut vault = vault();
    let (here, there) = (person(&mut vault, "a first person"), person(&mut vault, "a second person"));
    let turn = turn(&mut vault, "who can look at the pump");
    // The Owner's own row, by the core's verb: reversible work asks nobody (a claim is undone by its release). On
    // the second machine no Owner sits to say yes, so each claim is written by its own machine at once.
    vault.never_ask_for_reversible_work();
    let mut far = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut far);
    far.reopen();
    let line = |machine: &mut proofs_host::Vault| {
        let mut keys: Vec<_> = machine.stored_rows().into_iter().map(|(key, _)| key).filter(|key| key.table == pack_room_participation::kinds::CLAIM).collect();
        machine.reopen();
        keys.sort();
        keys
    };

    write_as(&mut vault, &here, verbs::CLAIM, &claim(&turn, here.person.0)).expect("the first person takes the free line on the first machine");
    write_as(&mut far, &there, verbs::CLAIM, &claim(&turn, there.person.0)).expect("the second takes it on the second machine, where it is free still");
    let (ours, theirs) = (line(&mut vault), line(&mut far));
    assert_eq!((ours.len(), theirs.len()), (1, 1), "each machine wrote one row");
    assert_ne!(ours, theirs, "two rows, two keys");

    vault.exchange_with(&mut far);
    let mut both: Vec<_> = ours.into_iter().chain(theirs).collect();
    both.sort();
    assert_eq!((line(&mut vault), line(&mut far)), (both.clone(), both.clone()), "both rows stay on both machines, and the meeting wrote none");
    let (holder, other) = if here.person.0 < there.person.0 { (&here, &there) } else { (&there, &here) };
    for machine in [&mut vault, &mut far] {
        write_as(machine, holder, verbs::CLAIM, &claim(&turn, holder.person.0)).expect("the holder's second claim is answered the same");
        let held = write_as(machine, other, verbs::CLAIM, &claim(&turn, other.person.0)).expect_err("the other person finds the line held");
        assert_eq!(held.word.as_str(), "room.line_held", "{}", held.why);
    }
    assert_eq!((line(&mut vault), line(&mut far)), (both.clone(), both), "one holder, the same on every machine, and no row more");
}

/// The old claim door, whole (ARCH-0006a), through the Gate. An agent that the turn does not name and that holds
/// no open task of its thread claims no turn, the one that names nobody included: `room.not_addressed`, and no
/// row. A task made from ANOTHER turn is no ground. A person still may claim a turn that names nobody. An agent
/// that holds an open task made from the turn is admitted: the door asks `tasks.list` as the agent's own call,
/// with the turn's own id as the origin and for a task it holds (the role `Task`), in the form `tasks` reads.
#[test]
fn an_agent_with_no_task_claims_no_turn_that_names_nobody_a_person_may_and_the_holder_of_its_task_may() {
    use pack_room_participation::forms::{TASKS_ROLE_TASK, TasksListArgs};
    use pack_tasks::forms::{ListArgs, Role};
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let (turn, other) = (turn(&mut vault, "who can look at the pump"), turn(&mut vault, "another turn"));
    let held_by = |vault: &mut proofs_host::Vault, holder| assert_eq!(who(vault, std::slice::from_ref(&turn)).awaiting, vec![AwaitedSeen { turn: id_of(&turn), holder: Some(holder) }]);

    let unasked = write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect_err("an agent claims no turn that names nobody");
    assert_eq!(unasked.word.as_str(), "room.not_addressed", "{}", unasked.why);
    task_from(&mut vault, &other, &resident);
    let elsewhere_only = write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect_err("a task made from another turn is no ground");
    assert_eq!(elsewhere_only.word.as_str(), "room.not_addressed", "{}", elsewhere_only.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 0, "no refused claim wrote a row");

    // A person still may: the Owner, as himself, takes the line of the turn that names nobody, and frees it.
    let owner_id = vault.owner_person().0;
    proofs_host::done(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, owner_id)), &verbs::CLAIM);
    held_by(&mut vault, owner_id);
    proofs_host::done(answer_of(&mut vault, verbs::RELEASE, &release(&turn, owner_id, 1)), &verbs::RELEASE);

    // The holder of an open task made from the turn is admitted.
    task_from(&mut vault, &turn, &resident);
    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect("the holder of the turn's task takes its line");
    held_by(&mut vault, agent);

    // The door's question is spelt as `tasks` reads it: the same bytes as that pack's own form.
    let ours = TasksListArgs { asked: Some(agent), origin: Some(id_of(&turn)), role: Some(TASKS_ROLE_TASK), live_only: true, count: 1, after: None };
    let theirs = ListArgs { asked: Some(agent), origin: Some(id_of(&turn)), role: Some(Role::Task), live_only: true, count: 1, after: None, ready_only: false };
    assert_eq!(postcard::to_allocvec(&ours).expect("plain data"), postcard::to_allocvec(&theirs).expect("plain data"));
}

/// Sentence 4, its second half: after a close, a reopen and a tick no claim comes back held. And what every pack
/// owes: the same result once after a close, a reopen and a tick.
#[test]
fn after_a_close_a_reopen_and_a_tick_no_released_claim_comes_back_held_and_a_held_one_stays_held_once() {
    let mut vault = vault();
    let (first, second) = (agent(&mut vault, "a first agent"), agent(&mut vault, "a second agent"));
    let (freed, kept) = (turn(&mut vault, "a turn whose line is freed"), turn(&mut vault, "a turn whose line stays held"));
    for (turn, holder) in [(&freed, &first), (&kept, &first), (&freed, &second), (&kept, &second)] {
        task_from(&mut vault, turn, holder);
    }
    write_as(&mut vault, &first, verbs::CLAIM, &claim(&freed, first.person.0)).expect("claimed");
    write_as(&mut vault, &first, verbs::RELEASE, &release(&freed, first.person.0, 1)).expect("released");
    write_as(&mut vault, &first, verbs::CLAIM, &claim(&kept, first.person.0)).expect("claimed");
    let before = rows_of_the_pack(&mut vault);

    vault.reopen();
    vault.ticks(2);
    assert_eq!(rows_of_the_pack(&mut vault), before, "the reopen and the tick wrote no row and dropped none");
    assert_eq!(who(&mut vault, &[freed.clone(), kept.clone()]).awaiting, vec![AwaitedSeen { turn: id_of(&kept), holder: Some(first.person.0) }], "the freed line is free; the held one is held by the same agent");
    write_as(&mut vault, &second, verbs::CLAIM, &claim(&freed, second.person.0)).expect("the freed line is taken by another agent");
    assert_eq!(write_as(&mut vault, &second, verbs::CLAIM, &claim(&kept, second.person.0)).expect_err("held").word.as_str(), "room.line_held");
}

/// What every pack owes: a second reader who must not see does not see. A person with no power is refused in the
/// room's own place; a member of another place, who holds the power there, is told nothing of this room's line, and
/// may not ask in this place; a claim on a turn the caller is not shown is refused as a turn that is not there.
#[test]
fn a_reader_with_no_power_is_refused_and_a_member_of_another_place_is_told_nothing_of_this_rooms_line() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let turn = turn(&mut vault, "who can look at the pump");
    task_from(&mut vault, &turn, &resident);
    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect("claimed");
    let card = OfferPostArgs { room: room(), thread: None, source: turn.clone(), agent, offers: "offers the tide tables".to_string(), artifact: None, share: 0, deadline: None };
    write_as(&mut vault, &resident, verbs::OFFER_POST, &card).expect("a card stands in the room before the outsider reads");
    let asked = WhoArgs { room: room(), thread: None, turns: vec![turn.clone()] };
    let shown = who(&mut vault, std::slice::from_ref(&turn));
    assert_eq!((shown.awaiting.len(), shown.cards.len()), (1, 1), "the Owner is told the line and the card: there is something to hide");

    let no_power = vault.let_in("a person with no Grant", None);
    refused(vault.call_as(&no_power.key, verbs::WHO, &asked, home()));
    let outsider = vault.let_in("a member of another place", Some(elsewhere()));
    refused(vault.call_as(&outsider.key, verbs::WHO, &asked, home()));
    let told: Who = proofs_host::decode(&proofs_host::done(vault.call_as(&outsider.key, verbs::WHO, &asked, elsewhere()), &verbs::WHO).0);
    assert_eq!((told.awaiting, told.cards), (Vec::new(), Vec::new()), "with the power, in another place: nothing of this room");

    // A turn that stands in another place is not shown to an act at the room's place: no claim is written on it.
    let far = turn_at(&mut vault, "a turn in another place", elsewhere());
    assert_eq!(write_as(&mut vault, &resident, verbs::CLAIM, &claim(&far, agent)).expect_err("not shown").word.as_str(), "room.not_in_thread");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1);
}

/// Sentence 8, its first half, with the pack's body switched off: erasing the row a claim is written from (where a
/// turn of `talk` will stand, a note stands) erases its claim rows, and the claims of another turn stand.
#[test]
fn erasing_a_turn_erases_its_claim_rows_with_the_packs_body_switched_off() {
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let (erased, kept) = (turn(&mut vault, "a turn that is erased"), turn(&mut vault, "a turn that stays"));
    for turn in [&erased, &kept] {
        task_from(&mut vault, turn, &resident);
        write_as(&mut vault, &resident, verbs::CLAIM, &claim(turn, agent)).expect("claimed");
    }
    write_as(&mut vault, &resident, verbs::RELEASE, &release(&erased, agent, 1)).expect("released");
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
    let resident = agent(&mut vault, "an agent");
    let agent = resident.person.0;
    let turn = turn(&mut vault, "who can look at the pump");
    task_from(&mut vault, &turn, &resident);
    proofs_host::done(vault.set(None, keys::POSTURE, Value::Name(Name::new("silent"))), &Name::new("setting.set"));
    let held_back = write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect_err("a silent agent takes no line");
    assert_eq!(held_back.word.as_str(), "room.posture_holds");
    assert!(held_back.why.contains(keys::POSTURE.as_str()), "the refusal names the key: {}", held_back.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 0, "no claim was written");
    proofs_host::done(vault.set(None, keys::POSTURE, Value::Name(Name::new("chime"))), &Name::new("setting.set"));
    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, agent)).expect("back at chime the same claim is taken");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1);
}

/// The old claim scrub, as far as a read can keep it: after an agent's erase no ANSWER names it. Before the erase
/// `room.who` and the refusal of a second claim name the holder of the line; after it the turn's line is still
/// held (nobody may take it over before the roster's read says who stands there), and neither answer names the
/// erased agent. NOT PASSED with need ROOM-N1: the stored claim row of the standing turn still holds the id.
#[test]
fn after_an_agents_erase_no_answer_names_it_as_the_holder_of_a_line() {
    let mut vault = vault();
    let (leaves, stays) = (agent(&mut vault, "an agent that is erased"), agent(&mut vault, "a second agent"));
    let (erased, second) = (leaves.person.0, stays.person.0);
    let turn = turn(&mut vault, "who can look at the pump");
    for holder in [&leaves, &stays] {
        task_from(&mut vault, &turn, holder);
    }
    write_as(&mut vault, &leaves, verbs::CLAIM, &claim(&turn, erased)).expect("claimed");
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, vec![AwaitedSeen { turn: id_of(&turn), holder: Some(erased) }], "before the erase the holder is named");
    // The Owner is shown an agent's own row: his own claim (as himself) is refused with the holder's name while that
    // row stands, so the same refusal after the erase has a name it could give.
    let owner_id = vault.owner_person().0;
    let named = refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, owner_id)));
    assert!(named.word.as_str() == "room.line_held" && named.why.ends_with(&erased.to_hex()), "before the erase the refusal names the holder: {}", named.why);

    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, erased), core_vault::log::log_place());
    assert_eq!(who(&mut vault, std::slice::from_ref(&turn)).awaiting, Vec::new(), "no answer of room.who names the erased agent");
    let held = write_as(&mut vault, &stays, verbs::CLAIM, &claim(&turn, second)).expect_err("held");
    assert_eq!(held.word.as_str(), "room.line_held", "the line is still held: only the roster's read may say that its holder is gone");
    let unnamed = refused(answer_of(&mut vault, verbs::CLAIM, &claim(&turn, owner_id)));
    assert!(unnamed.word.as_str() == "room.line_held" && !unnamed.why.contains(&erased.to_hex()), "the refusal names no erased agent, to the Owner either: {}", unnamed.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1, "the claim row of the standing turn stays (need ROOM-N1)");
}
