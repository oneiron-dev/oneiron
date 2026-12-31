//! The registered JSON form through the Gate, including the receipt and the
//! rows the store actually kept (or did not keep).
#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_base::register::Name;
use core_decls::grant::powers;
use core_gate::CallAnswer;
use core_gate::core_body::part_a::{memory::VAULT_COMMIT, words};
use core_gate::kinds::TABLE_RECEIPT;
use core_gate::open::vault_place;
use core_memory::shapes::{KIND_CLAIM, KIND_RECORD};
use core_memory::{
    BeliefState, ClaimBody, EdgeBody, EntityBody, KIND_CONTACT, RecordBody, Source, Stake,
    claim_id, claim_key, edge_key, entity_id, entity_key, lineage_of, record_id, record_key,
};
use core_pack_api::forms::FormWalker;
use core_rows::scope::{Axis, Place, Window, level};
use core_rows::store::{RowKey, View};
use laboratory::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

struct Args(Value, Vec<u8>);

impl FormWalker for Args {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name == Name::new("vault.commit_args") {
            self.1 = encode(&serde_json::from_value::<T>(self.0.take()).unwrap());
        }
    }
    fn bytes(&mut self, _: Name) {}
}

fn commit(lab: &mut Lab, who: Option<&Device>, place: Place, items: Vec<Value>) -> CallAnswer {
    let mut args = Args(json!({"items": items}), Vec::new());
    core_gate_bodies::forms::all(&mut args);
    let frame = lab.frame(&VAULT_COMMIT, args.1, place);
    let request = lab.request(VAULT_COMMIT, frame, place);
    lab.tell(who, &request)
}

fn entity(origin: u8, label: &str) -> Value {
    json!({"put_entity": {
        "kind": KIND_CONTACT, "origin": [origin], "label": label,
        "fields": {}, "level": level::PUBLIC, "written_from": []
    }})
}

fn record(origin: u8) -> Value {
    json!({"put_record": {
        "kind": KIND_RECORD, "origin": [origin], "text": "arrival", "fields": {},
        "level": level::PUBLIC, "source": Source::UserStated, "written_from": []
    }})
}

const LIVES_IN: Name = Name::new("test.lives_in");
const KNOWS: Name = Name::new("test.knows");

fn claim(subject: Value, origin: u8, city: &str) -> Value {
    json!({
        "kind": KIND_CLAIM, "subject": subject, "predicate": LIVES_IN, "value": city,
        "holds": Window::ALWAYS, "source": Source::UserStated, "stake": Stake::Ordinary,
        "level": level::PUBLIC, "written_from": [], "origin": [origin]
    })
}

fn edge(to: usize) -> Value {
    json!({"put_edge": {
        "from": {"item": 0}, "to": {"item": to}, "relation": KNOWS,
        "level": level::PUBLIC, "written_from": []
    }})
}

#[test]
fn cm9_vault_commit_atomic_batch_with_intra_batch_item_refs() {
    let mut lab = Lab::rooted();
    let before = lab.rows().scan(&TABLE_RECEIPT, b"").len();
    let items = vec![
        entity(1, "Ana"),
        entity(2, "Bo"),
        json!({"state_claim": claim(json!({"item": 0}), 3, "Lisbon")}),
        edge(1),
    ];
    let (output, receipt) = done(commit(&mut lab, OWNER, vault_place(), items));
    let keys: Vec<RowKey> = decode(&output);
    let a = entity_id(&KIND_CONTACT, &[1]);
    let b = entity_id(&KIND_CONTACT, &[2]);
    assert_eq!(
        keys,
        [
            entity_key(a),
            entity_key(b),
            claim_key(a, claim_id(a, &LIVES_IN, &[3])),
            edge_key(a, b, &KNOWS)
        ]
    );
    let rows = lab.rows();
    assert_eq!(receipt.verb, VAULT_COMMIT);
    assert_eq!(rows.scan(&TABLE_RECEIPT, b"").len(), before + 1);
    for key in &keys {
        assert!(receipt.changed.contains(key));
        assert_eq!(rows.get(key).unwrap().stamp.basis, receipt.id.0);
    }
    assert_eq!(
        rows.get(&keys[0])
            .unwrap()
            .read::<EntityBody>()
            .unwrap()
            .label,
        "Ana"
    );
    assert_eq!(
        rows.get(&keys[1])
            .unwrap()
            .read::<EntityBody>()
            .unwrap()
            .label,
        "Bo"
    );
    assert_eq!(
        rows.get(&keys[2])
            .unwrap()
            .read::<ClaimBody>()
            .unwrap()
            .subject,
        a
    );
    let link: EdgeBody = rows.get(&keys[3]).unwrap().read().unwrap();
    assert_eq!((link.from, link.to), (a, b));
}

#[test]
fn cm9_vault_commit_refusal_aborts_entire_batch_and_names_failing_index() {
    let mut lab = Lab::rooted();
    let contact = entity_key(entity_id(&KIND_CONTACT, &[1]));
    let evidence = record_key(record_id(&KIND_RECORD, &[2]));
    for items in [
        vec![record(2), edge(0)],
        vec![entity(1, "Ana"), edge(1)],
        vec![entity(1, "Ana"), edge(5)],
        vec![record(2), json!({"withdraw_claim": {"claim": {"item": 2}}})],
    ] {
        let refusal = refused(commit(&mut lab, OWNER, vault_place(), items));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
        assert!(refusal.why.starts_with("item 1:"), "{refusal}");
        assert!(lab.rows().get(&contact).is_none());
        assert!(lab.rows().get(&evidence).is_none());
    }
}

#[test]
fn cm9_vault_commit_agent_source_stamped_generated_and_out_of_place_refused() {
    let mut lab = Lab::rooted();
    let agent = lab.let_in_agent("Pip", &[powers::WORK, powers::READ]);
    let mut belief = claim(json!({"item": 1}), 3, "Lisbon");
    belief["written_from"] = json!([{"item": 0}]);
    let items = vec![record(1), entity(2, "Ana"), json!({"state_claim": belief})];
    let (output, _) = done(commit(&mut lab, Some(&agent), vault_place(), items));
    let keys: Vec<RowKey> = decode(&output);
    let rows = lab.rows();
    let evidence: RecordBody = rows.get(&keys[0]).unwrap().read().unwrap();
    let belief: ClaimBody = rows.get(&keys[2]).unwrap().read().unwrap();
    assert_eq!(evidence.writer.id, agent.person.0);
    assert_eq!(evidence.source, Source::Generated);
    assert_eq!(belief.source, Source::Generated);
    assert!(
        lineage_of(&rows, &keys[2])
            .unwrap()
            .written_from
            .contains(&keys[0])
    );

    // The entity stands at the whole vault, outside this narrower facet.
    let facet = Place {
        facet: Axis::One(id("garden")),
        ..vault_place()
    };
    let items = vec![record(4), entity(2, "Changed")];
    let refusal = refused(commit(&mut lab, Some(&agent), facet, items));
    assert_eq!(refusal.word, words::OUTSIDE_THE_PLACE);
    assert!(refusal.why.starts_with("item 1:"), "{refusal}");
    assert!(
        lab.rows()
            .get(&record_key(record_id(&KIND_RECORD, &[4])))
            .is_none()
    );
    assert_eq!(lab.rows().get(&keys[1]), rows.get(&keys[1]));
}

#[test]
fn cm9_vault_commit_supersedes_and_withdraws_staged_claims() {
    let mut lab = Lab::rooted();
    let key = lab.keep_entity(OWNER, KIND_CONTACT, "Ana", vault_place());
    let subject = json!({"id": entity_of(&key)});
    let mut newer = claim(subject.clone(), 2, "Porto");
    newer["replaces"] = json!({"item": 0});
    newer["written_from"] = json!([{"key": key}]);
    let items = vec![
        json!({"state_claim": claim(subject, 1, "Lisbon")}),
        json!({"supersede_claim": newer}),
        json!({"withdraw_claim": {"claim": {"item": 1}}}),
    ];
    let (output, _) = done(commit(&mut lab, OWNER, vault_place(), items));
    let keys: Vec<RowKey> = decode(&output);
    assert_eq!(keys[1], keys[2]);
    let rows = lab.rows();
    let old: ClaimBody = rows.get(&keys[0]).unwrap().read().unwrap();
    let new: ClaimBody = rows.get(&keys[1]).unwrap().read().unwrap();
    assert_eq!(old.belief, BeliefState::Replaced);
    assert_eq!(new.belief, BeliefState::Withdrawn);
    assert!(
        lineage_of(&rows, &keys[1])
            .unwrap()
            .written_from
            .contains(&key)
    );
}

#[test]
fn cm9_vault_commit_rejects_empty_and_oversized_batches() {
    let mut lab = Lab::rooted();
    for items in [vec![], vec![entity(1, "Ana"); 257]] {
        let refusal = refused(commit(&mut lab, OWNER, vault_place(), items));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
        assert!(refusal.why.contains("256"), "{refusal}");
    }
}
