//! A resident proved by its own key before a native seat acts for it: made from the very definition and version it is
//! known by, still on, and holding no more than it was admitted with, at its place alone.
#[path = "../src/native/resident.rs"]
mod resident;

use core_pack_api::ContentHash;
use pack_agent_definitions::forms::Definition;
use proofs_host::between::Between;
use proofs_host::program::{Home, Seat, definition, read, with, world};
use resident::{Reference, prove};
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
    fn new(fields: &Value) -> Self {
        let home = Home::with(&["notes", "agentdef"]);
        let saved = home.owner(
            "agentdef.save",
            json!({"definition":null,"after":null,"fields":fields}),
        );
        Self {
            definition: saved["made"]["definition"].clone(),
            home,
        }
    }

    /// A resident of the definition's newest version, its wide admission given back for these powers at the world.
    fn admitted(&self, name: &str, version: u32, powers: &[&str]) -> (Seat, Reference) {
        let home = &self.home;
        let admitted = home.owner(
            "agentdef.admit",
            json!({"definition": self.definition, "version": version}),
        );
        let agent = &admitted["agent"];
        let seat = home.keyed(name, agent);
        home.revoke(&seat);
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
}

#[test]
fn native_resident() {
    let fields = with(&definition(&POWERS, json!([])), json!({"models":["b","a"]}));
    let desk = Desk::new(&fields);
    let (home, definition_id) = (&desk.home, &desk.definition);
    let (seat, known) = desk.admitted("cedar", 1, &POWERS);
    let proved = prove(&home.seats, &seat.key(), &known).unwrap();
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
        assert!(prove(&home.seats, &seat.key(), &known).is_err());
    }
    assert!(prove(&home.seats, &other.key(), &known).is_err());

    // More than its bound, or a Grant of the whole vault, ends the proof; so does what the Owner switches.
    let wider = home.give(seat.holder(), &["notes.create"]);
    assert!(
        prove(&home.seats, &seat.key(), &known)
            .unwrap_err()
            .contains("exceeds max_powers")
    );
    home.take_back(&wider);
    let switch = |verb: &str| home.owner(verb, json!({ "definition": definition_id }));
    switch("agentdef.set_off");
    assert!(prove(&home.seats, &seat.key(), &known).is_err());
    switch("agentdef.set_on");
    assert!(prove(&home.seats, &seat.key(), &known).is_ok());

    // A tighter version is not taken over by itself: its own resident is admitted, and the old one is none.
    let tighter = with(
        &fields,
        json!({"bound": definition(&POWERS[..3],json!([]))["bound"]}),
    );
    home.owner(
        "agentdef.save",
        json!({"definition": definition_id, "after": 1, "fields": tighter}),
    );
    assert!(prove(&home.seats, &seat.key(), &known).is_err());
    let (second, of_second) = desk.admitted("second", 2, &POWERS[..3]);
    assert!(prove(&home.seats, &second.key(), &of_second).is_ok());
    home.owner(
        "people.put_out",
        json!({"person": second.id, "how": "Remove"}),
    );
    assert!(prove(&home.seats, &second.key(), &of_second).is_err());
}

// A kit must not stand in for a resident's own key.
#[test]
fn a_recovery_kit_never_proves_a_resident() {
    use host_node::door::OwnKey;

    let desk = Desk::new(&definition(&POWERS, json!([])));
    let (seat, known) = desk.admitted("cedar", 1, &POWERS);
    prove(&desk.home.seats, &seat.key(), &known).unwrap();
    let kit_at = desk.home.file("kit");
    let contents = format!("{}\n{}\n", host_node::RECOVERY_KIT_HEAD, "5e".repeat(32));
    std::fs::write(&kit_at, contents).unwrap();
    let kit = OwnKey::of_kit(&kit_at).unwrap();

    // Answer the real challenge. Even an attempted call under the kit must fail this guard.
    let door = Between::stopping(&desk.home.seats, |_| true);
    let why = prove(&door.door, &kit, &known).expect_err("a recovery kit proved the resident");
    let seen = door.asked();
    assert!(seen.iter().any(|request| request["method"] == "challenge"));
    assert!(!seen.iter().any(|request| request["method"] == "call"));
    assert!(
        why.contains("recovery kit is not a resident own key"),
        "{why}"
    );
}
