use crate::recall::{claim, contact, id_of};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityId, edge_key};
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{Reply, Signal};
use proofs_host::program::{Home, read, with, word, world};
use serde_json::{Value, json};

const PUT: &str = "memory.put_edge";
const SET: &str = "memory.set_edge_weight";

fn edge(from: EntityId, to: EntityId, relation: &str) -> Value {
    json!({"from":from,"to":to,"relation":relation,"level":0,"written_from":[]})
}

fn refused(answer: Value) -> Value {
    assert_eq!(word(&answer), "memory.no_such_row", "{answer}");
    let data = &answer["error"]["data"];
    let receipt = &data["receipt"];
    json!([
        data["word"],
        data["why"],
        receipt["end"],
        receipt["word"],
        receipt["changed"]
    ])
}

#[test]
fn put_edge_and_set_edge_weight_walk_through_the_door_and_hide_unshown_entities() {
    let home = Home::with(&["recall"]);
    home.never_ask();
    let entity = |place: &Value, origin: &str, label: &str| {
        let args = with(&contact(label), json!({"origin":origin.as_bytes()}));
        let key = home.owner_at(place, "memory.put_entity", args);
        let id: EntityId = read(&json!(id_of(&key)));
        (key, id)
    };
    let (seed, heron) = entity(&home.place, "seed-heron", "heron by the weir");
    let (mill_key, mill) = entity(&home.place, "neighbor-mill", "old watermill");
    let (orchard_key, orchard) = entity(&home.place, "neighbor-orchard", "apple orchard");
    let state = |key: &Value, predicate: &str, words: &str, origin: &str| -> RowKey {
        let args = with(
            &claim(key, predicate, words),
            json!({"origin":origin.as_bytes()}),
        );
        read(&home.owner("memory.state_claim", args))
    };
    let lantern = state(
        &mill_key,
        "wonder.houses",
        "copper lantern hangs beside the mill wheel",
        "claim-mill",
    );
    let cider = state(
        &orchard_key,
        "wonder.grows",
        "russet cider trees line the stone terrace",
        "claim-orchard",
    );
    let link = |to| edge(heron, to, "wonder.links_to");
    let toward_mill = home.owner(PUT, link(mill));
    home.owner(PUT, with(&link(orchard), json!({"weight":4.0})));
    let weight = |place: &Value, key: &Value| {
        let stored = home.owner_at(place, "memory.read_row", key.clone());
        stored["row"]["body"]["weight"].as_f64().unwrap()
    };
    assert_eq!(weight(&home.place, &toward_mill), 1.0);

    // No words overlap. The index must follow the heavier edge to rank these claims.
    let rank = |first: &RowKey, second: &RowKey| {
        let query =
            json!({"question":"quarterly invoices","kinds":[],"seeds":[seed],"effort":"medium"});
        let reply: Reply = read(&home.owner("recall.ask", query));
        let walk = |key: &RowKey| {
            let n = reply
                .rows
                .iter()
                .position(|row| row.key == *key)
                .expect("claim not served");
            let part = reply.rows[n]
                .parts
                .iter()
                .find(|part| part.signal == Signal::Walk)
                .unwrap();
            (n, part.value)
        };
        let [(a, strong), (b, weak)] = [first, second].map(walk);
        assert!(a < b && strong > weak && weak > 0.0, "{reply:?}");
        walk(&lantern).1
    };
    let before = rank(&cider, &lantern);

    let member = home.seat("member");
    home.member(&member);
    let reader = home.seat("reader-only");
    home.give(reader.holder(), &["memory.read"]);
    let elsewhere = world();
    let (_, hidden) = entity(&elsewhere, "secret-entity", "cellar ledger");
    let (_, other) = entity(&elsewhere, "secret-entity-2", "cellar vault");
    let absent = EntityId::of(&[b"memory.contact", b"never-created"]);

    // Hidden and absent endpoints must expose the same refusal, down to the receipt.
    let probe = |a, b| refused(home.call_as(&member, &home.place, PUT, edge(a, b, "wonder.probe")));
    let missing = probe(heron, absent);
    for (from, to) in [(heron, hidden), (hidden, heron), (absent, heron)] {
        assert_eq!(probe(from, to), missing);
        let key = edge_key(from, to, &Name::new("wonder.probe"));
        assert!(home.owner("memory.read_row", json!(key)).is_null());
    }

    let secret = with(
        &edge(hidden, other, "wonder.secret_link"),
        json!({"weight":2.0}),
    );
    let secret = home.owner_at(&elsewhere, PUT, secret);
    let missing = edge_key(heron, mill, &Name::new("wonder.never_created"));
    let reweight = |key: &Value| {
        let args = json!({"key":key,"weight":9.0});
        refused(home.call_as(&member, &home.place, SET, args))
    };
    assert_eq!(reweight(&secret), reweight(&json!(missing)));
    assert_eq!(weight(&elsewhere, &secret), 2.0);
    let raise = |weight: f64| json!({"key":toward_mill,"weight":weight});
    for (verb, args) in [
        (PUT, edge(mill, orchard, "wonder.denied")),
        (SET, raise(5.0)),
    ] {
        assert_eq!(
            word(&home.call_as(&reader, &home.place, verb, args)),
            "grant.missing_power"
        );
    }
    assert_eq!(weight(&home.place, &toward_mill), 1.0);
    assert_eq!(home.owner(SET, raise(16.0)), toward_mill);
    assert_eq!(weight(&home.place, &toward_mill), 16.0);
    assert!(rank(&lantern, &cider) > before);
}
