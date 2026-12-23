//! A resident proved by its own key before a native seat acts for it: made from the very definition and version it is
//! known by, still on, and holding no more than it was admitted with, at its place alone.
#[path = "../src/native/resident.rs"]
mod resident;

use core_pack_api::ContentHash;
use pack_agent_definitions::forms::Definition;
use proofs_host::program::{Home, Seat, read, with, world};
use resident::{Proved, Reference, prove};
use serde_json::{Value, json};

const POWERS: [&str; 4] = [
    "memory.read",
    "agentdef.seat_of",
    "agentdef.get",
    "notes.find",
];

struct Desk {
    home: Home,
    definition: Value,
}

impl Desk {
    /// A resident of the definition's newest version, its wide admission given back for these powers at the world.
    fn admitted(&self, name: &str, version: u32, powers: &[&str]) -> (Seat, Reference) {
        let home = &self.home;
        let admitted = home.owner(
            "agentdef.admit",
            json!({"definition": self.definition, "version": version}),
        );
        let agent = &admitted["agent"];
        let shown = home.owner("grant.show", Value::Null)["grants"].take();
        for grant in shown.as_array().unwrap() {
            if grant[0]["holder"]["id"] == *agent {
                home.take_back(grant[0]["id"].as_str().unwrap());
            }
        }
        let seat = home.keyed(name, agent);
        home.give(seat.holder(), powers);
        let reference = Reference {
            vault: read(&home.status["vault"]),
            place: read(&home.place),
            person: read(agent),
            definition: read(&self.definition),
            version,
            digest: read(&admitted["digest"]),
            max_powers: read(&json!(POWERS)),
        };
        (seat, reference)
    }

    fn prove(&self, seat: &Seat, reference: &Reference) -> Result<Proved, String> {
        prove(&self.home.seats, &seat.key(), reference)
    }
}

fn definition(powers: &[&str]) -> Value {
    json!({"name": "Cedar", "description": "a resident", "instructions": "Act only here.", "skills": [], "connectors": [], "models": ["b", "a"],
        "voice": null, "persona_hole": null, "seat": "loop", "bound": {"verbs": powers, "places": [], "propose_only": false}, "dials": []})
}

#[test]
fn native_resident() {
    let home = Home::with(&["notes", "agentdef"]);
    let fields = definition(&POWERS);
    let saved = home.owner(
        "agentdef.save",
        json!({"definition": null, "after": null, "fields": fields}),
    );
    let desk = Desk {
        definition: saved["made"]["definition"].clone(),
        home,
    };
    let (home, definition_id) = (&desk.home, &desk.definition);
    let (seat, known) = desk.admitted("cedar", 1, &POWERS);
    let proved = desk.prove(&seat, &known).unwrap();
    assert_eq!(
        (proved.instructions.as_str(), proved.models),
        ("Act only here.", vec!["b".to_string(), "a".into()])
    );
    let typed: Definition = read(&fields);
    assert_eq!(
        known.digest,
        ContentHash::of(&postcard::to_allocvec(&typed).unwrap())
    );

    // Known by anything else, or proved by another's key, it is not that resident.
    let other = home.seat("other");
    home.give(other.holder(), &POWERS);
    let wrong: [fn(&mut Reference); 5] = [
        |known| known.version = 2,
        |known| known.digest = ContentHash::of(b"other"),
        |known| known.place = read(&world()),
        |known| known.definition = known.person.0,
        |known| drop(known.max_powers.pop_last()),
    ];
    for change in wrong {
        let mut known = known.clone();
        change(&mut known);
        assert!(desk.prove(&seat, &known).is_err());
    }
    assert!(desk.prove(&other, &known).is_err());

    // More than its bound, or a Grant of the whole vault, ends the proof; so does what the Owner switches.
    let wider = home.give(seat.holder(), &["notes.create"]);
    assert!(
        desk.prove(&seat, &known)
            .unwrap_err()
            .contains("exceeds max_powers")
    );
    home.take_back(&wider);
    let switch = |verb: &str| home.owner(verb, json!({ "definition": definition_id }));
    switch("agentdef.set_off");
    assert!(desk.prove(&seat, &known).is_err());
    switch("agentdef.set_on");
    assert!(desk.prove(&seat, &known).is_ok());

    // A tighter version is not taken over by itself: its own resident is admitted, and the old one is none.
    let tighter = with(&fields, json!({"bound": definition(&POWERS[..3])["bound"]}));
    home.owner(
        "agentdef.save",
        json!({"definition": definition_id, "after": 1, "fields": tighter}),
    );
    assert!(desk.prove(&seat, &known).is_err());
    let (second, of_second) = desk.admitted("second", 2, &POWERS[..3]);
    assert!(desk.prove(&second, &of_second).is_ok());
    home.owner(
        "people.put_out",
        json!({"person": second.id, "how": "Remove"}),
    );
    assert!(desk.prove(&second, &of_second).is_err());
}

// A kit must not stand in for a resident's own key.
#[test]
fn a_recovery_kit_never_proves_a_resident() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Place;
    use host_node::door::OwnKey;
    use pack_agent_definitions::{admitted_agent_id, agent_name};
    use std::collections::BTreeSet;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    let dir = tempfile::tempdir().expect("a folder");
    let kit_at = dir.path().join("kit");
    std::fs::write(
        &kit_at,
        format!("{}\n{}\n", host_node::RECOVERY_KIT_HEAD, "5e".repeat(32)),
    )
    .expect("a kit file");
    let kit = OwnKey::of_kit(&kit_at).expect("the kit's keys");

    let id = |label: &str| Id::of(Purpose::new("test.resident_kit"), &[label.as_bytes()]);
    let (vault, definition) = (id("vault"), id("definition"));
    let digest = ContentHash::of(b"a definition");
    let asked = core_pack_api::AdmitOfActArgs {
        agent: agent_name(&definition),
        digest,
        label: String::new(),
        grant: core_pack_api::GrantAsked::default(),
    };
    let reference = Reference {
        vault,
        place: Place::whole_world(id("world")),
        person: admitted_agent_id(&asked),
        definition,
        version: 1,
        digest,
        max_powers: BTreeSet::from([Name::new("memory.read")]),
    };

    let door = dir.path().join("door.sock");
    let listener = UnixListener::bind(&door).expect("a door socket");
    listener.set_nonblocking(true).expect("a polling door");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let machine = serde_json::to_value(id("machine")).expect("a machine in JSON");
    let server = {
        let (seen, stop) = (Arc::clone(&seen), Arc::clone(&stop));
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let (seen, machine) = (Arc::clone(&seen), machine.clone());
                        std::thread::spawn(move || {
                            let mut answers =
                                BufReader::new(stream.try_clone().expect("the door's other half"));
                            let mut line = String::new();
                            if answers.read_line(&mut line).unwrap_or(0) == 0 {
                                return;
                            }
                            let request: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                            let method = request
                                .get("method")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            seen.lock().unwrap().push(method.clone());
                            let reply = match method.as_str() {
                                "beat" => json!({"jsonrpc": "2.0", "id": 0, "result": {}}),
                                "challenge" => {
                                    json!({"jsonrpc": "2.0", "id": 1, "result": {"challenges": [{"challenge": {"vault": null, "machine": machine, "nonce": vec![7u8; 32], "at": 20}}]}})
                                }
                                _ => {
                                    json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32000, "message": "refused"}})
                                }
                            };
                            let _ = writeln!(stream, "{reply}");
                            let _ = stream.flush();
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        })
    };

    let proved = prove(&door, &kit, &reference);
    stop.store(true, Ordering::SeqCst);
    let _ = server.join();
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter().any(|m| m == "challenge"),
        "no challenge at the door: {seen:?}"
    );
    assert!(
        !seen.iter().any(|m| m == "call"),
        "a call went out under the kit: {seen:?}"
    );
    let why = proved.expect_err("a recovery kit proved the resident");
    assert!(
        why.contains("recovery kit is not a resident own key"),
        "{why}"
    );
}
