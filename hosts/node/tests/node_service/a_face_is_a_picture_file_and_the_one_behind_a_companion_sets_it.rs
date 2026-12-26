//! A person's face at the WebSocket door on loopback: either a bare number (as before) or an
//! uploaded picture file (`artifacts.upload`), set under the rename authority rule (self, the
//! person behind a companion, or an Owner acting directly), read via `people.read` +
//! `artifacts.read` without widening any file read, omitted when erased or withheld, and
//! backward-compatible with stored number faces.

use core_people::PersonId;
use core_rows::memory::{EntityId, TABLE_ENTITY, entity_draft, read_entity};
use core_rows::store::{Batch, Change, Expected, RowKey};
use host_node::door::{OwnKey, RawAnswer, ws_client};
use proofs_host::kit::artifact;
use proofs_host::program::{Home, Seat, output, read, shown, text, word, world};
use serde_json::{Value, json};
use std::net::TcpStream;

struct WsClient {
    wire: ws_client::Wire<TcpStream>,
    key: OwnKey,
    next_id: u64,
}

impl WsClient {
    fn connect(home: &Home, seat: &Seat, addr: &str) -> Self {
        Self {
            wire: home.connect_ws(seat, addr, None),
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

    fn close(mut self) {
        self.wire.close().expect("close WebSocket wire");
    }
}

fn face_of<'a>(who: &'a Value, person: &Value) -> Option<&'a Value> {
    who["faces"]
        .as_array()
        .expect("faces array")
        .iter()
        .find(|pair| &pair[0] == person)
        .map(|pair| &pair[1])
}

#[test]
fn a_face_told_as_a_bare_number_is_set_as_that_number() {
    let home = Home::with(&[]);
    home.never_ask();
    let addr = text(&home.status["ws_door"]).to_string();

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    let pip = home.seat("Pip");
    home.member(&alice);
    home.member(&bob);
    home.owner(
        "people.bind_companion",
        json!({"agent": pip.id, "behind": alice.id}),
    );

    let mut alice_ws = WsClient::connect(&home, &alice, &addr);
    let mut bob_ws = WsClient::connect(&home, &bob, &addr);

    // Setting one's own face as a bare number works as before and reads back as that bare number.
    let set_own = alice_ws.ask(json!({
        "verb": "people.set_own_face",
        "args": { "face": 7 },
    }));
    assert_eq!(set_own["result"]["answer"], "done", "{}", shown(&set_own));
    assert!(
        set_own["result"]["receipt"]["under"]
            .as_array()
            .expect("receipt.under")
            .is_empty(),
        "setting own face stands on the person alone"
    );

    // Setting a companion's face as a bare number works and reads back as that bare number.
    let set_pip = alice_ws.ask(json!({
        "verb": "people.set_own_face",
        "args": { "person": pip.id, "face": 11 },
    }));
    assert_eq!(set_pip["result"]["answer"], "done", "{}", shown(&set_pip));

    let who = bob_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert_eq!(face_of(&who, &alice.id), Some(&json!(7)));
    assert_eq!(face_of(&who, &pip.id), Some(&json!(11)));

    // Clearing with null removes the face while keeping the companion's number face.
    alice_ws.done(json!({
        "verb": "people.set_own_face",
        "args": { "face": null },
    }));
    let after_clear = bob_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert!(face_of(&after_clear, &alice.id).is_none());
    assert_eq!(face_of(&after_clear, &pip.id), Some(&json!(11)));

    // Malformed face payloads are refused at the door form check.
    for bad in [json!("7"), json!(-1), json!({ "Number": 7 })] {
        let refused = alice_ws.ask(json!({
            "verb": "people.set_own_face",
            "args": { "face": bad },
        }));
        assert_eq!(word(&refused), "host.door_frame", "{}", shown(&refused));
    }

    alice_ws.close();
    bob_ws.close();
}

#[test]
fn a_person_sets_a_picture_as_their_face_and_another_member_reads_its_bytes_at_the_door() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();
    let addr = text(&home.status["ws_door"]).to_string();

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    let outsider = home.person("Outsider");
    home.member(&alice);
    home.member(&bob);
    let other_world = world();
    home.member_at(&outsider, &other_world);

    let mut alice_ws = WsClient::connect(&home, &alice, &addr);
    let mut bob_ws = WsClient::connect(&home, &bob, &addr);
    let mut outsider_ws = WsClient::connect(&home, &outsider, &addr);

    let picture = b"\x89PNG\r\n\x1a\nalice face portrait bytes".to_vec();
    let uploaded = alice_ws.done(json!({
        "verb": "artifacts.upload",
        "place": home.place,
        "args": {
            "file": null,
            "name": "alice.png",
            "media_type": "image/png",
            "bytes": picture,
            "fork_from": null,
            "made_from": null,
        },
    }));
    let file = uploaded["file"].clone();
    let version = uploaded["version"].as_u64().expect("version number");
    assert_eq!(version, 1);

    let set_reply = alice_ws.ask(json!({
        "verb": "people.set_own_face",
        "args": {
            "face": { "file": file, "version": version },
        },
    }));
    assert_eq!(
        set_reply["result"]["answer"],
        "done",
        "{}",
        shown(&set_reply)
    );
    assert!(
        set_reply["result"]["receipt"]["under"]
            .as_array()
            .expect("receipt.under")
            .is_empty(),
        "setting own face stands on the person alone"
    );

    // Another member at the file's place sees the picture face in `people.read` and reads bytes.
    let who = bob_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    let face = face_of(&who, &alice.id).expect("Alice's picture face shown to Bob");
    assert_eq!(face["file"], file);
    assert_eq!(face["version"], version);
    assert_eq!(face["place"], home.place);

    let read_back = bob_ws.done(json!({
        "verb": "artifacts.read",
        "place": face["place"],
        "args": {
            "artifact": artifact(&face["file"]),
            "version": face["version"],
            "from": 0,
            "len": null,
        },
    }));
    let bytes: Vec<u8> = read(&read_back["bytes"]);
    assert_eq!(bytes, picture);
    assert_eq!(read_back["name"], "alice.png");
    assert_eq!(read_back["media_type"], "image/png");

    // A member at a disjoint world is shown Alice in `people.read` with no face (withheld) and
    // gains no read of her picture file.
    let outsider_who = outsider_ws.done(json!({
        "verb": "people.read",
        "place": other_world,
        "args": null,
    }));
    assert!(
        outsider_who["people"]
            .as_array()
            .expect("people")
            .iter()
            .any(|pair| pair[0] == alice.id),
        "outsider sees Alice in the roster"
    );
    assert!(
        face_of(&outsider_who, &alice.id).is_none(),
        "withheld face file is omitted from people.read"
    );
    let refused_other = outsider_ws.ask(json!({
        "verb": "artifacts.read",
        "place": other_world,
        "args": {
            "artifact": artifact(&file),
            "version": version,
            "from": 0,
            "len": null,
        },
    }));
    assert_eq!(word(&refused_other), "artifacts.no_such_artifact");
    let refused_home = outsider_ws.ask(json!({
        "verb": "artifacts.read",
        "place": home.place,
        "args": {
            "artifact": artifact(&file),
            "version": version,
            "from": 0,
            "len": null,
        },
    }));
    assert_eq!(word(&refused_home), "grant.missing_power");

    alice_ws.close();
    bob_ws.close();
    outsider_ws.close();
}

#[test]
fn the_person_behind_a_companion_sets_its_face_and_a_member_neither_behind_it_nor_an_owner_is_refused_by_the_renames_word()
 {
    let home = Home::with(&["artifacts"]);
    home.never_ask();
    let addr = text(&home.status["ws_door"]).to_string();

    let mika = home.person("Mika");
    let vera = home.person("Vera");
    let pip = home.seat("Pip");
    let owner = home.owner_key("owner-ws");
    home.member(&mika);
    home.member(&vera);
    home.owner(
        "people.bind_companion",
        json!({"agent": pip.id, "behind": mika.id}),
    );

    let mut mika_ws = WsClient::connect(&home, &mika, &addr);
    let mut vera_ws = WsClient::connect(&home, &vera, &addr);
    let mut owner_ws = WsClient::connect(&home, &owner, &addr);

    let picture = b"\x89PNG\r\n\x1a\npip companion portrait".to_vec();
    let uploaded = mika_ws.done(json!({
        "verb": "artifacts.upload",
        "place": home.place,
        "args": {
            "file": null,
            "name": "pip.png",
            "media_type": "image/png",
            "bytes": picture,
            "fork_from": null,
            "made_from": null,
        },
    }));
    let file = uploaded["file"].clone();
    let version = uploaded["version"].as_u64().expect("version");

    // Mika (non-Owner behind Pip) sets Pip's face standing on herself alone.
    let set_by_behind = mika_ws.ask(json!({
        "verb": "people.set_own_face",
        "args": {
            "person": pip.id,
            "face": { "file": file, "version": version },
        },
    }));
    assert_eq!(
        set_by_behind["result"]["answer"],
        "done",
        "{}",
        shown(&set_by_behind)
    );
    assert!(
        set_by_behind["result"]["receipt"]["under"]
            .as_array()
            .expect("receipt.under")
            .is_empty(),
        "setting companion's face stands on the person behind it alone"
    );

    let who = vera_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    let pip_face = face_of(&who, &pip.id).expect("Pip's face visible to Vera");
    assert_eq!(pip_face["file"], file);
    assert_eq!(pip_face["version"], version);
    let bytes: Vec<u8> = read(
        &vera_ws.done(json!({
            "verb": "artifacts.read",
            "place": pip_face["place"],
            "args": {
                "artifact": artifact(&pip_face["file"]),
                "version": pip_face["version"],
                "from": 0,
                "len": null,
            },
        }))["bytes"],
    );
    assert_eq!(bytes, picture);

    // Vera (neither behind Pip nor an Owner) is refused with the exact rename word.
    let rename_refusal = vera_ws.ask(json!({
        "verb": "people.rename",
        "args": { "person": pip.id, "label": "Hijacked" },
    }));
    let rename_word = word(&rename_refusal).to_string();
    assert_eq!(rename_word, "grant.missing_power");

    for attempt in [
        json!(9),
        json!({ "file": file, "version": version }),
        Value::Null,
    ] {
        let refused = vera_ws.ask(json!({
            "verb": "people.set_own_face",
            "args": { "person": pip.id, "face": attempt },
        }));
        assert_eq!(word(&refused), rename_word);
    }

    // An Owner acting directly clears Pip's face.
    owner_ws.done(json!({
        "verb": "people.set_own_face",
        "args": { "person": pip.id, "face": null },
    }));
    let after_clear = vera_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert!(face_of(&after_clear, &pip.id).is_none());

    mika_ws.close();
    vera_ws.close();
    owner_ws.close();
}

#[test]
fn an_erased_face_file_leaves_people_read_answering_with_no_face() {
    let home = Home::with(&["artifacts"]);
    home.never_ask();
    let addr = text(&home.status["ws_door"]).to_string();

    let alice = home.person("Alice");
    let bob = home.person("Bob");
    home.member(&alice);
    home.member(&bob);

    let mut alice_ws = WsClient::connect(&home, &alice, &addr);
    let mut bob_ws = WsClient::connect(&home, &bob, &addr);

    let uploaded = alice_ws.done(json!({
        "verb": "artifacts.upload",
        "place": home.place,
        "args": {
            "file": null,
            "name": "gone.png",
            "media_type": "image/png",
            "bytes": b"\x89PNG\r\n\x1a\nerase me".to_vec(),
            "fork_from": null,
            "made_from": null,
        },
    }));
    let file = uploaded["file"].clone();
    let version = uploaded["version"].as_u64().expect("version");

    alice_ws.done(json!({
        "verb": "people.set_own_face",
        "args": { "face": { "file": file, "version": version } },
    }));

    let before = bob_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert!(face_of(&before, &alice.id).is_some());

    // Owner erases the uploaded file; the erase purges the file and version rows in its commit.
    home.owner_at(&home.place, "memory.erase", artifact(&file));

    let after = bob_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert!(
        after["people"]
            .as_array()
            .expect("people")
            .iter()
            .any(|pair| pair[0] == alice.id),
        "Alice stays on the roster after her face file is erased"
    );
    assert!(
        face_of(&after, &alice.id).is_none(),
        "erased face file yields no face in people.read"
    );

    alice_ws.close();
    bob_ws.close();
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
    let status = home.ask("status", json!({}))["result"].take();
    let addr = text(&status["ws_door"]).to_string();

    let mut mika_ws = WsClient::connect(&home, &mika, &addr);
    let who = mika_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert_eq!(face_of(&who, &mika.id), Some(&json!(42)));

    // Writing a number face through the WebSocket door keeps the same plain decimal representation.
    mika_ws.done(json!({
        "verb": "people.set_own_face",
        "args": { "face": 7 },
    }));
    let updated = mika_ws.done(json!({
        "verb": "people.read",
        "place": home.place,
        "args": null,
    }));
    assert_eq!(face_of(&updated, &mika.id), Some(&json!(7)));
    mika_ws.close();

    home.stop();
    {
        let store = home.machine.closed_store();
        let snap = store.snapshot();
        let (_, body) = read_entity(&snap, &EntityId(mika_id.0)).expect("Mika's person entity row");
        assert_eq!(body.fields.get("face").map(String::as_str), Some("7"));
    }
}
