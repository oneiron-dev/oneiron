//! End-to-end door proof for `memory.put_edge` and `memory.set_edge_weight` through a running
//! `oneiron run` with no custom pack of the caller's (only the shipped `recall` pack installed).

use core_pack_api::base::{Id, fingerprint::Purpose, register::Name};
use core_pack_api::rows::memory::{EntityId, edge_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::forms::{Reply, Signal};
use proofs_host::program::{Home, read, word};
use serde_json::{Value, json};

/// A query sharing zero words with any entity or claim put in this test.
const UNRELATED_QUERY: &str = "quarterly invoices";

fn entity_id_of(row_key: &Value) -> EntityId {
    let key: RowKey = read(row_key);
    EntityId(Id::from_stored(&key.key).expect("an entity RowKey carries a 33-byte Id"))
}

fn put_entity(home: &Home, place: &Value, origin: &[u8], label: &str) -> (Value, EntityId) {
    let key = home.owner_at(
        place,
        "memory.put_entity",
        json!({
            "kind": "memory.contact",
            "origin": origin,
            "label": label,
            "fields": {},
            "level": 0,
            "written_from": []
        }),
    );
    let id = entity_id_of(&key);
    (key, id)
}

fn state_claim(
    home: &Home,
    place: &Value,
    subject: EntityId,
    predicate: &str,
    value: &str,
    origin: &[u8],
) -> Value {
    home.owner_at(
        place,
        "memory.state_claim",
        json!({
            "kind": "memory.claim",
            "subject": subject,
            "predicate": predicate,
            "value": value,
            "holds": {"from": null, "until": null},
            "source": "UserStated",
            "stake": "Ordinary",
            "level": 0,
            "written_from": [],
            "origin": origin
        }),
    )
}

fn ask_medium(home: &Home, seed: &Value) -> Reply {
    let raw = home.owner(
        "recall.ask",
        json!({
            "question": UNRELATED_QUERY,
            "kinds": [],
            "seeds": [seed],
            "effort": "medium"
        }),
    );
    read(&raw)
}

fn walk_signal(reply: &Reply, target: &RowKey) -> f32 {
    reply
        .rows
        .iter()
        .find(|row| row.key == *target)
        .and_then(|row| row.parts.iter().find(|part| part.signal == Signal::Walk))
        .map(|part| part.value)
        .unwrap_or_else(|| panic!("row {target:?} not served with Walk signal: {reply:?}"))
}

fn position_of(reply: &Reply, target: &RowKey) -> usize {
    reply
        .rows
        .iter()
        .position(|row| row.key == *target)
        .unwrap_or_else(|| panic!("row {target:?} not found in reply: {reply:?}"))
}

fn refusal_shape(answer: &Value) -> Value {
    let data = &answer["error"]["data"];
    json!({
        "word": data["word"],
        "why": data["why"],
        "end": data["receipt"]["end"],
        "receipt_word": data["receipt"]["word"],
        "changed": data["receipt"]["changed"],
    })
}

#[test]
fn put_edge_and_set_edge_weight_walk_through_the_door_and_hide_unshown_entities() {
    let home = Home::with(&["recall"]);
    home.never_ask();

    // 1. Put entities, claims sharing no word with the query, and edges through the door with NO
    //    custom pack: `e1 -> e2` omits `weight` (defaulting to 1.0); `e1 -> e3` uses weight 4.0.
    let (e1_key, e1) = put_entity(&home, &home.place, b"seed-heron", "heron by the weir");
    let (_e2_key, e2) = put_entity(&home, &home.place, b"neighbor-mill", "old watermill");
    let (_e3_key, e3) = put_entity(&home, &home.place, b"neighbor-orchard", "apple orchard");

    let claim_two_json = state_claim(
        &home,
        &home.place,
        e2,
        "wonder.houses",
        "copper lantern hangs beside the mill wheel",
        b"claim-mill",
    );
    let claim_three_json = state_claim(
        &home,
        &home.place,
        e3,
        "wonder.grows",
        "russet cider trees line the stone terrace",
        b"claim-orchard",
    );
    let claim_two: RowKey = read(&claim_two_json);
    let claim_three: RowKey = read(&claim_three_json);

    let edge_one_two = home.owner(
        "memory.put_edge",
        json!({
            "from": e1,
            "to": e2,
            "relation": "wonder.links_to",
            "level": 0,
            "written_from": []
        }),
    );
    let read_default = home.owner("memory.read_row", edge_one_two.clone());
    assert_eq!(
        read_default["row"]["body"]["weight"].as_f64(),
        Some(1.0),
        "omitted weight must default to 1.0: {read_default}"
    );

    let _edge_one_three = home.owner(
        "memory.put_edge",
        json!({
            "from": e1,
            "to": e3,
            "relation": "wonder.links_to",
            "weight": 4.0,
            "level": 0,
            "written_from": []
        }),
    );

    // 2. `recall.ask` at `medium` seeded with e1 walks the indexed `memory.edge` rows and serves
    //    the claims about e2 and e3, with e3's claim outranking e2's before reweighting.
    let before = ask_medium(&home, &e1_key);
    let c2_walk_before = walk_signal(&before, &claim_two);
    let c3_walk_before = walk_signal(&before, &claim_three);
    assert!(
        c2_walk_before > 0.0 && c3_walk_before > c2_walk_before,
        "expected claim_three ({c3_walk_before}) > claim_two ({c2_walk_before}) > 0 before reweight"
    );
    assert!(
        position_of(&before, &claim_three) < position_of(&before, &claim_two),
        "weight 4.0 neighbor claim should rank before default 1.0 neighbor claim"
    );

    // 3. A member with access only to `home.place` cannot link to an entity in another world
    //    outside their reach, nor reweight a hidden edge there; refusals match absent targets
    //    identically (zero edge committed, zero leak). A seat without `memory.write` is refused
    //    with `grant.missing_power`.
    let member = home.seat("member");
    home.member(&member);
    let reader_only = home.seat("reader-only");
    home.give(reader_only.holder(), &["memory.read"]);

    let elsewhere = json!(Place::whole_world(Id::of(
        Purpose::new("test.memory_put_edge.world"),
        &[b"hidden-world"],
    )));
    let (_hidden_key, hidden) = put_entity(&home, &elsewhere, b"secret-entity", "cellar ledger");
    let absent = EntityId::of(&[b"memory.contact", b"never-created"]);

    let refused_hidden_to = home.call_as(
        &member,
        &home.place,
        "memory.put_edge",
        json!({
            "from": e1,
            "to": hidden,
            "relation": "wonder.probe",
            "level": 0,
            "written_from": []
        }),
    );
    let refused_absent_to = home.call_as(
        &member,
        &home.place,
        "memory.put_edge",
        json!({
            "from": e1,
            "to": absent,
            "relation": "wonder.probe",
            "level": 0,
            "written_from": []
        }),
    );
    assert_eq!(word(&refused_hidden_to), "memory.no_such_row");
    assert_eq!(
        refusal_shape(&refused_hidden_to),
        refusal_shape(&refused_absent_to),
        "hidden target must refuse identically to absent target"
    );
    let refused_hidden_from = home.call_as(
        &member,
        &home.place,
        "memory.put_edge",
        json!({
            "from": hidden,
            "to": e1,
            "relation": "wonder.probe",
            "level": 0,
            "written_from": []
        }),
    );
    assert_eq!(
        refusal_shape(&refused_hidden_from),
        refusal_shape(&refused_absent_to),
        "hidden source endpoint must refuse identically to absent endpoint"
    );

    // Zero edge was committed for either refused attempt.
    let probe_rel = Name::new("wonder.probe");
    for candidate in [
        edge_key(e1, hidden, &probe_rel),
        edge_key(hidden, e1, &probe_rel),
    ] {
        let seen = home.owner("memory.read_row", json!(candidate));
        assert!(seen.is_null(), "no edge should be committed: {seen}");
    }

    // Owner puts a hidden edge in `elsewhere`; member gets the exact same refusal as on an absent
    // edge key when calling `memory.set_edge_weight`.
    let (_hidden_two_key, hidden_two) =
        put_entity(&home, &elsewhere, b"secret-entity-2", "cellar vault");
    let hidden_edge = home.owner_at(
        &elsewhere,
        "memory.put_edge",
        json!({
            "from": hidden,
            "to": hidden_two,
            "relation": "wonder.secret_link",
            "weight": 2.0,
            "level": 0,
            "written_from": []
        }),
    );
    let absent_edge = json!(edge_key(e1, e2, &Name::new("wonder.never_created")));
    let reweight_hidden = home.call_as(
        &member,
        &home.place,
        "memory.set_edge_weight",
        json!({"key": hidden_edge, "weight": 9.0}),
    );
    let reweight_absent = home.call_as(
        &member,
        &home.place,
        "memory.set_edge_weight",
        json!({"key": absent_edge, "weight": 9.0}),
    );
    assert_eq!(word(&reweight_hidden), "memory.no_such_row");
    assert_eq!(
        refusal_shape(&reweight_hidden),
        refusal_shape(&reweight_absent),
        "hidden edge reweight must refuse identically to absent edge"
    );

    // Authority matches `memory.put_entity` (`memory.write`): a read-only seat is refused.
    let no_write_put = home.call_as(
        &reader_only,
        &home.place,
        "memory.put_edge",
        json!({
            "from": e2,
            "to": e3,
            "relation": "wonder.denied",
            "level": 0,
            "written_from": []
        }),
    );
    assert_eq!(word(&no_write_put), "grant.missing_power");
    let no_write_reweight = home.call_as(
        &reader_only,
        &home.place,
        "memory.set_edge_weight",
        json!({"key": edge_one_two.clone(), "weight": 5.0}),
    );
    assert_eq!(word(&no_write_reweight), "grant.missing_power");

    // 4. Call `memory.set_edge_weight` to raise `e1 -> e2` from 1.0 to 16.0; verify both
    //    `memory.read_row` and the next `recall.ask` walk reflect the new weight and flip order.
    let reweighted = home.owner(
        "memory.set_edge_weight",
        json!({"key": edge_one_two.clone(), "weight": 16.0}),
    );
    assert_eq!(reweighted, edge_one_two);
    let read_after = home.owner("memory.read_row", edge_one_two);
    assert_eq!(
        read_after["row"]["body"]["weight"].as_f64(),
        Some(16.0),
        "stored edge weight should update in place: {read_after}"
    );

    let after = ask_medium(&home, &e1_key);
    let c2_walk_after = walk_signal(&after, &claim_two);
    let c3_walk_after = walk_signal(&after, &claim_three);
    assert!(
        c2_walk_after > c2_walk_before && c2_walk_after > c3_walk_after,
        "expected claim_two ({c2_walk_after}) > claim_three ({c3_walk_after}) and > before ({c2_walk_before})"
    );
    assert!(
        position_of(&after, &claim_two) < position_of(&after, &claim_three),
        "reweighted 16.0 neighbor claim should now rank before 4.0 neighbor claim"
    );
}
