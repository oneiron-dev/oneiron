//! Room metadata through the host's walked forms, the signed Gate and the direct write.

use core_gate::core_body::{self, part_a::scope::*};
use core_gate::folded::{FoldContext, Folded};
use core_gate::tables::{build_tables, core_decl};
use core_gate::{CallAnswer, CoreFacts, Times};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::replica::CopyState;
use core_pack_api::rows::scope::{Axis, Moment, Place, ScopeValue, Window};
use core_pack_api::rows::store::{Row, RowKey, Stamp, View, Want};
use core_pack_api::{ActContext, ActInput, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use proofs_host::{Build, Machine, Vault, decode, done, refused};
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

#[test]
fn a_role_change_and_merge_refold_the_making_without_widening_the_read() {
    let mut v = Vault::open(Build::default());
    let member = v.let_in("Ben", Some(world()));
    let group = place("group");
    let room = created(&mut v, group, json!({"kind":"group", "title":TITLE}));
    let who = member.person.0;
    let add = RoomAdd {
        room,
        who,
        history: History::Full,
        role: None,
    };
    let added = v.owner_frame(
        ADD_TO_ROOM,
        frame(group, postcard::to_allocvec(&add).unwrap()),
        group,
    );
    v.done_or_confirmed(added, &ADD_TO_ROOM);
    let read = |v: &mut Vault| {
        let answer = v.call_signed(&member.key, READ_ROOMS, &Nothing, world());
        done(answer, &READ_ROOMS).0
    };
    let before = read(&mut v);
    assert_eq!(
        v.host().forms().output(&READ_ROOMS, &before).unwrap(),
        json!([{
            "room":room, "place":group, "in_now":true, "kind":"group", "title":TITLE
        }])
    );
    let mut other = v.pair_a_second_machine();
    let admin = Name::new("scope.room_role.admin");
    let role = RoomRole {
        room,
        who,
        role: admin.clone(),
    };
    let input = frame(group, postcard::to_allocvec(&role).unwrap());
    let changed = v.owner_frame(SET_ROOM_ROLE, input, group);
    v.done_or_confirmed(changed, &SET_ROOM_ROLE);
    created(
        &mut v,
        place("outside"),
        json!({"kind":"direct", "title":"private"}),
    );
    v.exchange_with(&mut other);
    for vault in [&mut v, &mut other] {
        vault.reopen();
        let query = ScopeRosterQuery {
            of: room,
            within: Window::ALWAYS,
            labels: false,
        };
        let answer = vault.call_signed(&member.key, READ_ROSTER, &query, group);
        let roster = decode::<Option<ScopeRoster>>(&done(answer, &READ_ROSTER).0).unwrap();
        let ben = roster.members.iter().find(|m| m.who == who).unwrap();
        assert_eq!(ben.role.as_ref(), Some(&admin));
        assert_eq!(read(vault), before);
    }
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

#[test]
fn the_unsigned_making_writes_both_rows_and_keeps_the_same_roster_head() {
    let machine = Machine::new();
    let mut opening = machine.opening();
    opening.start = core_gate::open::Start::NoRootYet;
    let host = proofs_host::open(opening);
    let place = place("agent");
    let actor = Holder::person(host.gate().first_person().unwrap().0);
    let machine_id = host.gate().machine();
    let forms = host.forms().clone();
    host.close();
    let view = machine.closed_store().snapshot();
    let tables = build_tables(&core_decl().unwrap(), &[], &view).unwrap();
    let at = Moment(machine.now());
    let times = Times {
        recording: at,
        authority: at,
    };
    let copy = CopyState {
        storage: machine_id,
        joined: true,
    };
    let context = FoldContext {
        tables: &tables,
        times,
        machine: machine_id,
        copy: &copy,
    };
    let folded = Folded::from_rows(&view, &context).unwrap();
    assert!(!folded.rooted);
    let facts = CoreFacts {
        folded: &folded,
        tables: &tables,
        machine: machine_id,
        copy,
        times,
        signer: None,
        large_bytes_of: &|_| vec![],
        parent_fields: &[],
        called_by: None,
        children_in_vault: &|_, _| vec![],
        owner_access_of: &|| core_pack_api::decls::grant::OwnerAccess::Closed,
    };
    let cx = ActContext {
        actor,
        for_whom: actor,
        place,
        settings: Default::default(),
        at,
        act: id("make"),
        scope: ScopeValue::nothing(actor.id, at),
    };
    let verb = |name| {
        core_body::all()
            .into_iter()
            .find(|v| v.decl.name == name)
            .unwrap()
    };
    let write =
        |args| (verb(MAKE_ROOM).run)(&cx, &view, &frame(place, args).encode(), &facts).unwrap();
    let legacy = write(vec![]);
    let args = forms
        .rpc_request_bytes(&MAKE_ROOM, json!({"kind":"agent"}))
        .unwrap()
        .unwrap();
    let made = write(args);
    assert!(made.acts.is_empty());
    assert_eq!(made.output, legacy.output);
    assert_eq!(made.batch.wants.len(), 2);
    assert!(made.batch.wants.starts_with(&legacy.batch.wants));
    let room: Id = decode(&made.output);
    let stamp = Stamp {
        who: actor.id,
        when: at,
        basis: cx.act,
        machine: machine_id,
    };
    let written = Direct(
        made.batch
            .wants
            .into_iter()
            .map(|w| {
                let Want::Put(draft) = w else {
                    panic!("expected a put")
                };
                draft.stamped(&stamp)
            })
            .collect(),
    );
    let key = RowKey::by_id(Name::new("scope.room_description"), room);
    assert_eq!(written.get(&key).unwrap().place, place);
    let read =
        (verb(READ_ROOMS).run)(&cx, &written, &ActInput::default().encode(), &facts).unwrap();
    assert_eq!(
        forms.output(&READ_ROOMS, &read.output).unwrap(),
        json!([{
            "room": room, "place": place, "in_now": true, "kind":"agent"
        }])
    );
}
