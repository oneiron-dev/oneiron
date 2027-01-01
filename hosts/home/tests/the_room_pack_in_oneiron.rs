use crate::project::members;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::named_by;
use core_pack_api::rows::conversation::TABLE_TURN;
use core_pack_api::rows::store::{Row, RowKey};
use pack_agent_dispatch::forms::Cause;
use pack_agent_dispatch::kinds::CURSOR;
use pack_agent_dispatch::wake_id;
use pack_talk::kept_forms::turn_row_key;
use proofs_host::kit::list;
use proofs_host::program::{Home, Seat, read, wait_for};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

const PACKS: [&str; 4] = ["talk", "tasks", "dispatch", "room"];

const POSTS: usize = 40;
const WARM_UP: usize = 5;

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

    let asked = json!({"room": home.room(&[]), "thread": null, "turns": []});
    assert_eq!(home.owner("room.who", asked)["awaiting"], json!([]));
}

#[test]
fn a_turn_in_a_room_wakes_each_agent_who_sits_there_once_and_nobody_else() {
    let mut home = Home::with(&PACKS);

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

    home.stop();
    let expected = BTreeSet::from([&ada, &bo].map(wake_of));
    assert_eq!(wakes(home.machine.stored_rows()), expected);
}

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

            // Leave the previous post’s asynchronous work out of the next sample.
            std::thread::sleep(Duration::from_millis(100));
            let start = Instant::now();
            home.by(writer, "talk.turn.post", post);
            took.push(start.elapsed().as_secs_f64() * 1_000.0);
        }
    }
    for (home, _, room, _) in &homes {
        let rows = home.turns(room, 64);
        assert_eq!(list(&rows["turns"]).len(), WARM_UP + POSTS + 1);
    }
    let [with, without] = took.map(|took| {
        let mut took = took[WARM_UP..].to_vec();
        took.sort_by(f64::total_cmp);
        took[POSTS / 2]
    });

    eprintln!("post p50 with room {with:.2} ms, without {without:.2} ms");
}
