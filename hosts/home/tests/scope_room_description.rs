//! Room metadata through the host's walked forms, the signed Gate and the direct write.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::scope::*;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use proofs_host::{Build, Vault, decode, done, refused};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const TITLE: &str = "  Salle 🛠️ — e\u{301} / 茶\n";

fn id(name: &str) -> Id {
    Id::of(
        Purpose::new("test.scope_room_description"),
        &[name.as_bytes()],
    )
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

fn place(name: &str) -> Place {
    Place {
        relationship: Axis::One(id(name)),
        ..world()
    }
}

fn frame(place: Place, args: Vec<u8>) -> ActInput {
    ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    }
}

fn make(v: &mut Vault, place: Place, input: Value) -> CallAnswer {
    let args = v
        .host()
        .forms()
        .rpc_request_bytes(&MAKE_ROOM, input)
        .unwrap()
        .unwrap();
    v.owner_frame(MAKE_ROOM, frame(place, args), place)
}

fn created(v: &mut Vault, place: Place, input: Value) -> Id {
    let bytes = done(make(v, place, input), &MAKE_ROOM).0;
    let room: Id = decode(&bytes);
    assert_eq!(bytes, postcard::to_allocvec(&room).unwrap());
    room
}

fn directory(v: &mut Vault, place: Place) -> (Vec<u8>, Value) {
    let bytes = done(v.owner_answer(READ_ROOMS, &Nothing, place), &READ_ROOMS).0;
    let json = v
        .host()
        .forms()
        .rpc_result_value(&READ_ROOMS, &bytes)
        .unwrap();
    (bytes, json)
}

#[test]
fn empty_makings_have_no_kind_and_mixed_lists_keep_the_legacy_prefix() {
    let mut v = Vault::open(Build::default());
    let forms = v.host().forms();
    let binding = forms.rpc_binding(&MAKE_ROOM).unwrap();
    assert_eq!(binding.input, Name::new("scope.make_room_input"));
    for empty in [Value::Null, json!({})] {
        let bytes = forms.rpc_request_bytes(&MAKE_ROOM, empty).unwrap().unwrap();
        assert_eq!(bytes, postcard::to_allocvec(&Nothing).unwrap());
    }
    for bad in [
        json!({"kind":"Group"}),
        json!({"title":"only"}),
        json!({"kind":"other"}),
    ] {
        assert!(forms.rpc_request_bytes(&MAKE_ROOM, bad).unwrap().is_err());
    }
    let old = place("old");
    let legacy = created(&mut v, old, Value::Null);
    let base = ScopeRoom {
        room: legacy,
        place: old,
        in_now: true,
    };
    let before = directory(&mut v, world());
    assert_eq!(before.0, postcard::to_allocvec(&vec![base]).unwrap());
    assert_eq!(
        before.1,
        json!([{"room":legacy, "place":old, "in_now":true}])
    );

    let channel = place("channel");
    let room = created(&mut v, channel, json!({"kind":"channel"}));
    let group = place("group");
    let group_id = created(&mut v, group, json!({"kind":"group", "title":TITLE}));
    let mut expected = [
        (legacy, before.1[0].clone()),
        (
            room,
            json!({"room":room, "place":channel, "in_now":true, "kind":"channel"}),
        ),
        (
            group_id,
            json!({"room":group_id, "place":group, "in_now":true,
                          "kind":"group", "title":TITLE}),
        ),
    ];
    expected.sort_by_key(|(id, _)| *id);
    let mixed = directory(&mut v, world());
    let prefix: Vec<ScopeRoom> = decode(&mixed.0);
    let mut legacy_view = [
        base,
        ScopeRoom {
            room,
            place: channel,
            in_now: true,
        },
        ScopeRoom {
            room: group_id,
            place: group,
            in_now: true,
        },
    ];
    legacy_view.sort_by_key(|entry| entry.room);
    assert_eq!(prefix, legacy_view);
    assert_eq!(mixed.1, json!(expected.map(|(_, entry)| entry)));
    for occupied in [old, channel, group] {
        let error = refused(make(
            &mut v,
            occupied,
            json!({"kind":"mirror", "title":"new"}),
        ));
        assert_eq!(error.word, Name::new("scope.place_has_a_room"));
    }
    v.reopen();
    assert_eq!(directory(&mut v, world()), mixed);
    assert_eq!(directory(&mut v, old), before);
    assert_eq!(
        directory(&mut v, channel).1,
        json!([{
            "room": room, "place": channel, "in_now": true, "kind":"channel"
        }])
    );
}

// Rows stamped from the direct body's batch, without a signed fold to write them.
struct Direct(BTreeMap<RowKey, Row>);

impl View for Direct {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0
            .iter()
            .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect()
    }
    fn seq(&self) -> u64 {
        1
    }
}
