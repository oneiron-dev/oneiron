//! Loopback WebSocket coverage of number and versioned picture faces.
use super::{face_of, fields, members, portrait, read_file, upload, visible};
use core_people::PersonId;
use core_rows::memory::{EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_rows::store::{Batch, Change, Expected, RowKey};
use host_node::door::{OwnKey, RawAnswer, ws_client};
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Seat, output, read, word, world};
use serde_json::{Value, json};
use std::net::TcpStream;

struct WsClient {
    wire: ws_client::Wire<TcpStream>,
    key: OwnKey,
    next_id: u64,
}

impl WsClient {
    fn connect(home: &Home, seat: &Seat) -> Self {
        Self {
            wire: home.connect_ws(seat, &home.ws_door(), None),
            key: seat.key(),
            next_id: 1,
        }
    }

    fn ask(&mut self, request: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let call_name = format!("face-ws-{id}");
        match self
            .wire
            .raw_call(&self.key, id, &call_name, request.to_string().as_bytes())
            .expect("WebSocket RPC answered")
        {
            RawAnswer::Reached { line, .. } => {
                serde_json::from_slice(&line).expect("JSON-RPC reply")
            }
            RawAnswer::NotReached { call } => panic!("WebSocket call {call} not reached"),
        }
    }

    fn done(&mut self, request: Value) -> Value {
        output(self.ask(request))
    }

    fn people(&mut self, place: &Value) -> Value {
        self.done(json!({"verb": "people.read", "place": place, "args": null}))
    }

    fn set(&mut self, args: Value) -> Value {
        self.ask(json!({"verb": "people.set_own_face", "args": args}))
    }

    fn set_directly(&mut self, args: Value) {
        let reply = self.set(args);
        assert_eq!(reply["result"]["receipt"]["under"], json!([]), "{reply}");
        output(reply);
    }

    fn upload(&mut self, home: &Home, name: &str, bytes: &[u8]) -> Value {
        portrait(
            self.done(json!({"verb": "artifacts.upload", "place": home.place,
                            "args": upload(name, bytes, Value::Null)})),
        )
    }

    fn check_picture(
        &mut self,
        home: &Home,
        person: &Seat,
        picture: &Value,
        name: &str,
        bytes: &[u8],
    ) {
        let people = self.people(&home.place);
        let face = visible(home, &people, &person.id, picture);
        let file = output(self.read(&face["place"], face));
        assert_eq!(read::<Vec<u8>>(&file["bytes"]), bytes);
        assert_eq!(file["name"], name);
        assert_eq!(file["media_type"], "image/png");
    }

    fn read(&mut self, place: &Value, face: &Value) -> Value {
        self.ask(json!({"verb": "artifacts.read", "place": place, "args": read_file(face)}))
    }

    fn close(mut self) {
        self.wire.close().expect("close WebSocket wire");
    }
}

fn pip(home: &Home, behind: &Seat) -> Seat {
    let pip = home.seat("Pip");
    home.owner(
        "people.bind_companion",
        json!({"agent": pip.id, "behind": behind.id}),
    );
    pip
}

#[test]
fn a_face_told_as_a_bare_number_is_set_as_that_number() {
    let (home, alice, bob) = members(&[]);
    let pip = pip(&home, &alice);
    let mut writer = WsClient::connect(&home, &alice);
    let mut reader = WsClient::connect(&home, &bob);
    writer.set_directly(json!({"face": 7}));
    output(writer.set(json!({"person": pip.id, "face": 11})));
    for expected in [Some(json!(7)), None] {
        if expected.is_none() {
            output(writer.set(json!({"face": null})));
        }
        let who = reader.people(&home.place);
        assert_eq!(face_of(&who, &alice.id), expected.as_ref());
        assert_eq!(face_of(&who, &pip.id), Some(&json!(11)));
    }
    for bad in [json!("7"), json!(-1), json!({"Number": 7})] {
        let refused = writer.set(json!({"face": bad}));
        assert_eq!(word(&refused), "host.door_frame", "{refused}");
    }
    writer.close();
    reader.close();
}

#[test]
fn a_person_sets_a_picture_as_their_face_and_another_member_reads_its_bytes_at_the_door() {
    let (home, alice, bob) = members(&["artifacts"]);
    let outsider = home.person("Outsider");
    let other = world();
    home.member_at(&outsider, &other);

    let mut writer = WsClient::connect(&home, &alice);
    let mut reader = WsClient::connect(&home, &bob);
    let mut guest = WsClient::connect(&home, &outsider);
    let bytes = b"\x89PNG\r\n\x1a\nalice face portrait bytes";
    let picture = writer.upload(&home, "alice.png", bytes);
    writer.set_directly(json!({"face": picture}));
    reader.check_picture(&home, &alice, &picture, "alice.png", bytes);
    let who = guest.people(&other);
    assert!(fields(&who, "people", &alice.id).next().is_some());
    assert!(face_of(&who, &alice.id).is_none());
    for (place, reason) in [
        (&other, "artifacts.no_such_artifact"),
        (&home.place, "grant.missing_power"),
    ] {
        assert_eq!(word(&guest.read(place, &picture)), reason);
    }
    writer.close();
    reader.close();
    guest.close();
}

#[test]
fn the_person_behind_a_companion_sets_its_face_and_a_member_neither_behind_it_nor_an_owner_is_refused_by_the_renames_word()
 {
    let (home, alice, bob) = members(&["artifacts"]);
    let pip = pip(&home, &alice);
    let mut behind = WsClient::connect(&home, &alice);
    let mut member = WsClient::connect(&home, &bob);
    let mut owner = WsClient::connect(&home, &home.owner_key("owner-ws"));
    let bytes = b"\x89PNG\r\n\x1a\npip companion portrait";
    let picture = behind.upload(&home, "pip.png", bytes);
    behind.set_directly(json!({"person": pip.id, "face": picture}));
    member.check_picture(&home, &pip, &picture, "pip.png", bytes);

    let rename = member
        .ask(json!({"verb": "people.rename", "args": {"person": pip.id, "label": "Hijacked"}}));
    assert_eq!(word(&rename), "grant.missing_power");
    for face in [json!(9), picture, Value::Null] {
        let refused = member.set(json!({"person": pip.id, "face": face}));
        assert_eq!(word(&refused), word(&rename));
    }
    output(owner.set(json!({"person": pip.id, "face": null})));
    assert!(face_of(&member.people(&home.place), &pip.id).is_none());
    behind.close();
    member.close();
    owner.close();
}

#[test]
fn an_erased_face_file_leaves_people_read_answering_with_no_face() {
    let (home, alice, bob) = members(&["artifacts"]);
    let mut writer = WsClient::connect(&home, &alice);
    let mut reader = WsClient::connect(&home, &bob);
    let bytes = b"\x89PNG\r\n\x1a\nerase me";
    let picture = writer.upload(&home, "gone.png", bytes);
    writer.set_directly(json!({"face": picture}));
    reader.check_picture(&home, &alice, &picture, "gone.png", bytes);

    home.owner_at(&home.place, "memory.erase", artifact(&picture["file"]));
    let who = reader.people(&home.place);
    assert!(fields(&who, "people", &alice.id).next().is_some());
    assert!(face_of(&who, &alice.id).is_none());
    writer.close();
    reader.close();
}
#[test]
fn a_face_kept_as_a_number_before_reads_as_that_number() {
    let mut home = Home::with(&[]);
    home.never_ask();
    let mika = home.person("Mika");
    home.member(&mika);
    let mika_id: PersonId = read(&mika.id);

    // Stop the host and write a face in the exact pre-row decimal-string format to the store.
    home.stop();
    {
        let (store, mut writer) = home.machine.closed_store_with_writer();
        let snap = store.snapshot();
        let key = RowKey::by_id(TABLE_ENTITY, mika_id.0);
        let (row, mut body) =
            read_entity(&snap, &EntityId(mika_id.0)).expect("Mika's person entity row");
        body.fields.insert("face".to_string(), "42".to_string());
        let batch = Batch::new()
            .expect(key, Expected::Version(row.version()))
            .put(entity_draft(EntityId(mika_id.0), row.place, &body));
        writer
            .apply(Change::from_batch(batch, &row.stamp))
            .expect("legacy numeric face written");
    }
    home.open();

    let mut ws = WsClient::connect(&home, &mika);
    assert_eq!(face_of(&ws.people(&home.place), &mika.id), Some(&json!(42)));
    output(ws.set(json!({"face": 7})));
    assert_eq!(face_of(&ws.people(&home.place), &mika.id), Some(&json!(7)));
    ws.close();

    home.stop();
    let store = home.machine.closed_store();
    let (_, body) = read_entity(&store.snapshot(), &EntityId(mika_id.0)).expect("person row");
    assert_eq!(body.fields.get("face").map(String::as_str), Some("7"));
}
