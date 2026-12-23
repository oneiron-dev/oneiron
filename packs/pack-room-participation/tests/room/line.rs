//! The claim line through the Gate, and what every pack owes on it.

use crate::{agent, answer_of, elsewhere, home, home_world, id_of, room, rows_of_the_pack, task_from, turn, turn_at, vault, who, write_as, write_as_at};
use pack_room_participation::forms::{AwaitedSeen, ClaimArgs, OfferPostArgs, ReleaseArgs, Who, WhoArgs};
use pack_room_participation::verbs;
use proofs_host::refused;

fn claim(turn: &core_pack_api::rows::store::RowKey, agent: core_pack_api::base::fingerprint::Id) -> ClaimArgs {
    ClaimArgs { room: room(), thread: None, turn: turn.clone(), agent }
}

fn release(turn: &core_pack_api::rows::store::RowKey, agent: core_pack_api::base::fingerprint::Id, generation: u64) -> ReleaseArgs {
    ReleaseArgs { room: room(), thread: None, turn: turn.clone(), agent, generation }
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
    // `tasks` gives a task of a project to someone on its roster alone. A seat is no Grant: what
    // the agent may do, and the place each claim below is judged at, stay as they were.
    vault.seat_on_project(beds, resident.person);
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

// Guards: a silenced agent must not claim the line and speak in the room.
#[test]
fn an_agent_whose_posture_is_silent_takes_no_line() {
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::setting::Value;
    use pack_room_participation::keys;
    let mut vault = vault();
    let resident = agent(&mut vault, "an agent");
    let holder = resident.person.0;
    let turn = turn(&mut vault, "who can look at the pump");
    task_from(&mut vault, &turn, &resident);
    vault.put_setting(keys::POSTURE, Value::Name(Name::new("silent")));
    let held_back = write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, holder)).expect_err("a silent agent takes no line");
    assert_eq!(held_back.word.as_str(), "room.posture_holds");
    assert!(held_back.why.contains(keys::POSTURE.as_str()), "the refusal names the key: {}", held_back.why);
    assert_eq!(rows_of_the_pack(&mut vault)[0], 0, "no claim was written");
    vault.put_setting(keys::POSTURE, Value::Name(Name::new("chime")));
    write_as(&mut vault, &resident, verbs::CLAIM, &claim(&turn, holder)).expect("back at chime the same claim is taken");
    assert_eq!(rows_of_the_pack(&mut vault)[0], 1);
}
