use crate::project::members;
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

const PACKS: [&str; 4] = ["talk", "tasks", "dispatch", "room"];

// An outsider's inbox would also hide a misdirected wake with an unreadable source.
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
