use crate::{
    Id, RowKey, agent, assign_work, elsewhere, home, id_of, room, rows_of_the_pack, task_from, turn, vault, who,
    write_as, write_as_at,
};
use core_pack_api::{base::register::Name, decls::setting::Value};
use pack_room_participation::forms::{AwaitedSeen, ClaimArgs, Claimed, ReleaseArgs, Released, Who, WhoArgs};
use pack_room_participation::{keys, kinds, verbs};
use proofs_host::{LetIn, Vault, models::encode, refused};

fn claim(turn: &RowKey, agent: Id) -> ClaimArgs {
    ClaimArgs { room: room(), thread: None, turn: turn.clone(), agent }
}

fn release(turn: &RowKey, agent: Id, generation: u64) -> ReleaseArgs {
    ReleaseArgs { room: room(), thread: None, turn: turn.clone(), agent, generation }
}

#[test]
fn a_claim_judged_at_a_narrower_place_writes_over_no_row_out_of_its_cut_and_no_generation_goes_back() {
    let mut v = vault();
    let beds = v.start_project("beds", home().world);
    let person = agent(&mut v, "an agent");
    let me = person.person.0;
    // Assigning a project task requires a seat, which confers no grant.
    v.seat_on_project(beds, person.person);
    let question = |v: &mut Vault, words| {
        let key = v.keep_record(words, beds);
        assign_work(v, beds, id_of(&key), &person);
        claim(&key, me)
    };
    let rows = |v: &mut Vault| {
        v.rows_and_reopen().into_iter().filter(|(key, _)| key.table == kinds::CLAIM).collect::<Vec<_>>()
    };
    let ask = question(&mut v, "who waters the beds");
    let cycle = |v: &mut Vault, generation| {
        write_as(v, &person, verbs::CLAIM, &ask).unwrap();
        write_as(v, &person, verbs::RELEASE, &release(&ask.turn, me, generation)).unwrap();
    };
    cycle(&mut v, 1);
    let before = rows(&mut v);
    assert_eq!(before.len(), 2);
    let line = std::slice::from_ref(&ask.turn);
    let free = who(&mut v, line).awaiting;
    let narrow = write_as_at(&mut v, &person, verbs::CLAIM, &ask, beds).unwrap_err();
    assert_eq!(narrow.word.as_str(), "gate.outside_the_place");
    assert_eq!(rows(&mut v), before);
    assert_eq!(who(&mut v, line).awaiting, free);

    cycle(&mut v, 2);
    assert_eq!(rows(&mut v).len(), 4);
    let fresh = question(&mut v, "who weeds the beds");
    write_as_at(&mut v, &person, verbs::CLAIM, &fresh, beds).unwrap();
    assert_eq!(rows(&mut v).len(), 5);
}

#[test]
fn an_agent_with_no_task_claims_no_turn_that_names_nobody_a_person_may_and_the_holder_of_its_task_may() {
    use pack_room_participation::forms::{TASKS_ROLE_TASK, TasksListArgs};
    use pack_tasks::forms::{ListArgs, Role};
    let mut v = vault();
    let resident = agent(&mut v, "an agent");
    let me = resident.person.0;
    let key = turn(&mut v, "who can look at the pump");
    let held_by = |v: &mut Vault, holder| {
        let awaiting = who(v, std::slice::from_ref(&key)).awaiting;
        assert_eq!(awaiting, [AwaitedSeen { turn: id_of(&key), holder: Some(holder) }]);
    };
    let take = |v: &mut Vault| write_as(v, &resident, verbs::CLAIM, &claim(&key, me));
    assert_eq!(take(&mut v).unwrap_err().word.as_str(), "room.not_addressed");
    let other = turn(&mut v, "another turn");
    task_from(&mut v, &other, &resident);
    assert_eq!(take(&mut v).unwrap_err().word.as_str(), "room.not_addressed");
    assert_eq!(rows_of_the_pack(&mut v)[0], 0);

    let owner = v.owner_person().0;
    let first: Claimed = v.owner_at(verbs::CLAIM, &claim(&key, owner), home());
    assert_eq!(first.generation, 1);
    held_by(&mut v, owner);
    let _: Released = v.owner_at(verbs::RELEASE, &release(&key, owner, 1), home());
    task_from(&mut v, &key, &resident);
    take(&mut v).unwrap();
    held_by(&mut v, me);

    let (asked, origin) = (Some(me), Some(id_of(&key)));
    let ours =
        TasksListArgs { asked, origin, role: Some(TASKS_ROLE_TASK), live_only: true, count: 1, after: None };
    let theirs =
        ListArgs { asked, origin, role: Some(Role::Task), live_only: true, count: 1, ..Default::default() };
    assert_eq!(encode(&ours), encode(&theirs));
}

#[test]
fn after_a_close_a_reopen_and_a_tick_no_released_claim_comes_back_held_and_a_held_one_stays_held_once() {
    let mut v = vault();
    let [a, b] = ["first", "second"].map(|name| agent(&mut v, name));
    let [freed, kept] = ["freed", "kept"].map(|name| turn(&mut v, name));
    let take = |v: &mut Vault, who: LetIn, key: &RowKey| write_as(v, &who, verbs::CLAIM, &claim(key, who.person.0));
    for holder in [a, b] {
        task_from(&mut v, &freed, &holder);
        task_from(&mut v, &kept, &holder);
    }
    take(&mut v, a, &freed).unwrap();
    write_as(&mut v, &a, verbs::RELEASE, &release(&freed, a.person.0, 1)).unwrap();
    take(&mut v, a, &kept).unwrap();
    let before = rows_of_the_pack(&mut v);
    v.ticks(2);
    assert_eq!(rows_of_the_pack(&mut v), before);
    let seen = who(&mut v, &[freed.clone(), kept.clone()]);
    assert_eq!(seen.awaiting, [AwaitedSeen { turn: id_of(&kept), holder: Some(a.person.0) }]);
    take(&mut v, b, &freed).unwrap();
    assert_eq!(take(&mut v, b, &kept).unwrap_err().word.as_str(), "room.line_held");
}

#[test]
fn a_reader_with_no_power_is_refused_and_a_member_of_another_place_is_told_nothing_of_this_rooms_line() {
    let mut v = vault();
    let resident = agent(&mut v, "an agent");
    let turn = turn(&mut v, "who can look at the pump");
    task_from(&mut v, &turn, &resident);
    let take = |v: &mut Vault, key: &RowKey| write_as(v, &resident, verbs::CLAIM, &claim(key, resident.person.0));
    take(&mut v, &turn).unwrap();
    crate::cards::post(&mut v, &resident, &turn);
    let asked = WhoArgs { room: room(), thread: None, turns: vec![turn.clone()] };
    let shown = who(&mut v, &asked.turns);
    assert_eq!((shown.awaiting.len(), shown.cards.len()), (1, 1));
    let no_power = v.let_in("no grant", None);
    let outsider = v.let_in("outsider", Some(elsewhere()));
    for reader in [no_power, outsider] {
        refused(v.call_as(&reader.key, verbs::WHO, &asked, home()));
    }
    let told: Who = v.done_by(Some(outsider.key), verbs::WHO, &asked, elsewhere());
    assert!(told.awaiting.is_empty() && told.cards.is_empty());
    let far = v.keep_record("another place", elsewhere());
    assert_eq!(take(&mut v, &far).unwrap_err().word.as_str(), "room.not_in_thread");
    assert_eq!(rows_of_the_pack(&mut v)[0], 1);
}

#[test]
fn an_agent_whose_posture_is_silent_takes_no_line() {
    let mut v = vault();
    let resident = agent(&mut v, "an agent");
    let turn = turn(&mut v, "who can look at the pump");
    task_from(&mut v, &turn, &resident);
    let args = claim(&turn, resident.person.0);
    v.put_setting(keys::POSTURE, Value::Name(Name::new("silent")));
    let refusal = write_as(&mut v, &resident, verbs::CLAIM, &args).unwrap_err();
    assert_eq!(refusal.word.as_str(), "room.posture_holds");
    assert!(refusal.why.contains(keys::POSTURE.as_str()), "{refusal:?}");
    assert_eq!(rows_of_the_pack(&mut v)[0], 0);
    v.put_setting(keys::POSTURE, Value::Name(Name::new("chime")));
    write_as(&mut v, &resident, verbs::CLAIM, &args).unwrap();
    assert_eq!(rows_of_the_pack(&mut v)[0], 1);
}
