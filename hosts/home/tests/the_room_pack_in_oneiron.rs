//! The room pack in the program itself: `room` comes into force beside `talk` and is there again at the next open, a
//! turn in a room wakes the agents who sit in it, and a post is timed with the pack in force and without it.
use core_pack_api::base::fingerprint::Id;
use core_pack_api::named_by;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{Row, RowKey};
use pack_agent_dispatch::forms::Cause;
use pack_agent_dispatch::kinds::CURSOR;
use pack_agent_dispatch::wake_id;
use pack_talk::kept_forms::turn_row_key;
use proofs_host::program::{Home, Seat, read, wait_for};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

/// `room`, behind the packs whose verbs it names.
const PACKS: [&str; 4] = ["talk", "tasks", "dispatch", "room"];

/// The posts that count, and those before them.
const POSTS: usize = 40;
const WARM_UP: usize = 5;

fn members<const N: usize>(home: &Home, labels: [&str; N]) -> [Seat; N] {
    labels.map(|label| {
        let seat = home.seat(label);
        home.member(&seat);
        seat
    })
}

/// The keys of the wakes that `dispatch` keeps.
fn wakes(rows: Vec<(RowKey, Row)>) -> BTreeSet<RowKey> {
    let keys = rows.into_iter().map(|(key, _)| key);
    keys.filter(|key| key.table == CURSOR && key.key.ends_with(b"/wake"))
        .collect()
}

#[test]
fn the_home_program_opens_with_the_room_pack_linked() {
    let mut home = Home::with(&PACKS);
    home.restart();
    let packs = home.owner("pack.list_catalogue", Value::Null)["packs"].take();
    let packs = packs.as_array().expect("a list of packs");
    for name in PACKS {
        let active = |pack: &Value| pack["name"] == name && pack["state"] == "Active";
        assert!(packs.iter().any(active), "{name}: {packs:?}");
    }
    for form in named_by(&pack_room_participation::declaration()) {
        let said = home.ask("form_schema", json!({ "form": form }));
        assert!(!said["result"]["schema"].is_null(), "{form}: {said}");
    }
    // A verb of its body answers.
    let asked = json!({"room": home.room(&[]), "thread": null, "turns": []});
    assert_eq!(home.owner("room.who", asked)["awaiting"], json!([]));
}

/// The turn names both who sit there: `room` wakes the agents a turn names, and nobody for a turn that names no one.
/// The third agent reads the same world and sits in no room.
#[test]
fn a_turn_in_a_room_wakes_each_agent_who_sits_there_once_and_nobody_else() {
    let mut home = Home::with(&PACKS);
    // A wake is a pack's call of another pack's verb: with no rule of the Owner's for such work it waits for his yes.
    home.never_ask();
    let [ada, bo, _elsewhere] = members(&home, ["ada", "bo", "elsewhere"]);
    let room = home.room(&[&ada, &bo]);
    let both = json!([{"Person": ada.id}, {"Person": bo.id}]);
    let post = home.post(&room, "Can you look at the pump?", both);
    let turn = home.owner("talk.turn.post", post)["turn"].take();

    let cause = Cause {
        kind: TABLE_TURN,
        row: turn_row_key(read(&room), read(&turn)),
    };
    let wake_of = |seat: &Seat| {
        let wake = wake_id(&read::<Id>(&seat.id), &cause);
        RowKey::new(CURSOR, [&wake.to_stored()[..], b"/wake"].concat())
    };
    wait_for("both wakes", || {
        let rows = home.machine.rows_so_far()?;
        (wakes(rows).len() >= 2).then_some(())
    });
    // All the wakes of a turn are asked for in one act of the pack's, which the stop waits for.
    home.stop();
    let expected = BTreeSet::from([&ada, &bo].map(wake_of));
    assert_eq!(wakes(home.machine.stored_rows()), expected);
}

/// What an agent waits for one post of its own to a room, which names another agent there. It is an agent's because
/// `room` has a hook before the posts of agents, and before nobody else's. The posts of the two homes take turns, so
/// what else the machine does falls on both.
#[test]
fn one_post_with_and_without_the_room_pack_prints_its_time() {
    let homes = [&PACKS[..], &PACKS[..3]].map(|packs| {
        let home = Home::with(packs);
        home.never_ask();
        let [writer, reader] = members(&home, ["writer", "reader"]);
        let room = home.room(&[&writer, &reader]);
        let opening = home.post(&room, "Start the log.", json!([{"Person": writer.id}]));
        home.owner("talk.turn.post", opening);
        (home, writer, room, json!([{"Person": reader.id}]))
    });
    let mut took = [vec![], vec![]];
    for _ in 0..WARM_UP + POSTS {
        for ((home, writer, room, named), took) in homes.iter().zip(&mut took) {
            let post = home.post(room, "The pump runs again.", named.clone());
            // What the post before left to do is done while no line comes, so it is no part of this one.
            std::thread::sleep(Duration::from_millis(100));
            let start = Instant::now();
            home.by(writer, "talk.turn.post", post);
            took.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
    }
    let [with, without] = took.map(|took| {
        let mut took = took[WARM_UP..].to_vec();
        took.sort_by(f64::total_cmp);
        took[POSTS / 2]
    });
    // On standard error: on standard output it would break the runner's own line of this test.
    eprintln!("post p50 with room {with:.2} ms, without {without:.2} ms");
}
