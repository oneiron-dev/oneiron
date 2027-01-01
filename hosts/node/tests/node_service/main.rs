mod a_face_is_a_picture_file_and_the_one_behind_a_companion_sets_it;
mod a_picture_face_asks_artifacts_read_and_taints_no_person_row;
#[path = "../node_suite_e/fleet_cache_list_and_make_room_host.rs"]
mod fleet_cache_list_and_make_room_host;
mod fleet_change_who_takes_work_host;
mod fleet_pool_account_and_card;
mod fleet_pool_return_and_reconnect;
mod rented_scope;
mod ws_rpc_forms;

use proofs_host::{
    kit::artifact,
    program::{Home, Seat},
};
use serde_json::{Value, json};

fn members(packs: &[&str]) -> (Home, Seat, Seat) {
    let home = Home::with(packs);
    home.never_ask();
    let alice = home.person("Alice");
    let bob = home.person("Bob");
    home.member(&alice);
    home.member(&bob);
    (home, alice, bob)
}

fn fields<'a>(who: &'a Value, table: &str, person: &'a Value) -> impl Iterator<Item = &'a Value> {
    who[table]
        .as_array()
        .unwrap_or_else(|| panic!("missing {table}: {who}"))
        .iter()
        .filter(move |pair| pair[0] == *person)
        .map(|pair| &pair[1])
}

fn face_of<'a>(who: &'a Value, person: &'a Value) -> Option<&'a Value> {
    fields(who, "faces", person).next()
}

fn upload(name: &str, bytes: &[u8], made_from: Value) -> Value {
    json!({"file": null, "name": name, "media_type": "image/png",
           "bytes": bytes, "fork_from": null, "made_from": made_from})
}

fn portrait(uploaded: Value) -> Value {
    assert_eq!(uploaded["version"], 1);
    assert!(!uploaded["file"].is_null());
    json!({"file": uploaded["file"], "version": uploaded["version"]})
}

fn read_file(face: &Value) -> Value {
    json!({"artifact": artifact(&face["file"]), "version": face["version"], "from": 0, "len": null})
}

#[track_caller]
fn visible<'a>(home: &Home, who: &'a Value, person: &'a Value, picture: &Value) -> &'a Value {
    let face = face_of(who, person).expect("member sees picture face");
    assert_eq!(face["place"], home.place);
    assert_eq!(face["file"], picture["file"]);
    assert_eq!(face["version"], picture["version"]);
    face
}
