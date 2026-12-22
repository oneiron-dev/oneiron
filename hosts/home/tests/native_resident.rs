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
