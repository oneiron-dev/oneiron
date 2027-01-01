//! The registered JSON form through the Gate, including the receipt and the
//! rows the store actually kept (or did not keep).
use crate::laboratory::*;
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
use core_rows::memory::claim_of_key;
use core_rows::scope::{Axis, Place, Window, level};
use core_rows::store::{RowKey, View};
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

fn entity(origin: impl AsRef<[u8]>, label: &str) -> Value {
    json!({"put_entity": {
        "kind": KIND_CONTACT, "origin": origin.as_ref(), "label": label,
        "fields": {}, "level": level::PUBLIC, "written_from": []
    }})
}

fn record(origin: impl AsRef<[u8]>, text: &str) -> Value {
    json!({"put_record": {
        "kind": KIND_RECORD, "origin": origin.as_ref(), "text": text, "fields": {},
        "level": level::PUBLIC, "source": Source::UserStated, "written_from": []
    }})
}

const LIVES_IN: Name = Name::new("test.lives_in");
const KNOWS: Name = Name::new("test.knows");

fn claim(subject: Value, origin: impl AsRef<[u8]>, city: &str) -> Value {
    json!({
        "kind": KIND_CLAIM, "subject": subject, "predicate": LIVES_IN, "value": city,
        "holds": Window::ALWAYS, "source": Source::UserStated, "stake": Stake::Ordinary,
        "level": level::PUBLIC, "written_from": [], "origin": origin.as_ref()
    })
}

fn edge(to: usize) -> Value {
    json!({"put_edge": {
        "from": {"item": 0}, "to": {"item": to}, "relation": KNOWS,
        "level": level::PUBLIC, "written_from": []
    }})
}

fn read<T: DeserializeOwned>(rows: &dyn View, key: &RowKey) -> T {
    rows.get(key).unwrap().read().unwrap()
}

fn applied(lab: &mut Lab, items: Vec<Value>) -> (Vec<RowKey>, core_gate::Receipt) {
    let before = lab.rows().scan(&TABLE_RECEIPT, b"").len();
    let (output, receipt) = done(commit(lab, OWNER, vault_place(), items));
    let keys: Vec<RowKey> = decode(&output);
    let rows = lab.rows();
    assert_eq!(receipt.verb, VAULT_COMMIT);
    assert_eq!(rows.scan(&TABLE_RECEIPT, b"").len(), before + 1);
    for key in &keys {
        assert!(receipt.changed.contains(key));
        assert_eq!(rows.get(key).unwrap().stamp.basis, receipt.id.0);
    }
    (keys, receipt)
}

#[test]
fn cm9_vault_commit_atomic_batch_with_intra_batch_item_refs() {
    let mut lab = Lab::rooted();
    let items = vec![
        entity([1], "Ana"),
        entity([2], "Bo"),
        json!({"state_claim": claim(json!({"item": 0}), [3], "Lisbon")}),
        edge(1),
    ];
    let (keys, _) = applied(&mut lab, items);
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
    assert_eq!(read::<EntityBody>(&rows, &keys[0]).label, "Ana");
    assert_eq!(read::<EntityBody>(&rows, &keys[1]).label, "Bo");
    assert_eq!(read::<ClaimBody>(&rows, &keys[2]).subject, a);
    let link: EdgeBody = read(&rows, &keys[3]);
    assert_eq!((link.from, link.to), (a, b));
}

#[test]
fn cm9_vault_commit_refusal_aborts_entire_batch_and_names_failing_index() {
    let mut lab = Lab::rooted();
    let contact = entity_key(entity_id(&KIND_CONTACT, &[1]));
    let evidence = record_key(record_id(&KIND_RECORD, &[2]));
    for items in [
        vec![record([2], "arrival"), edge(0)],
        vec![entity([1], "Ana"), edge(1)],
        vec![entity([1], "Ana"), edge(5)],
        vec![
            record([2], "arrival"),
            json!({"withdraw_claim": {"claim": {"item": 2}}}),
        ],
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
    let mut belief = claim(json!({"item": 1}), [3], "Lisbon");
    belief["written_from"] = json!([{"item": 0}]);
    let items = vec![
        record([1], "arrival"),
        entity([2], "Ana"),
        json!({"state_claim": belief}),
    ];
    let (output, _) = done(commit(&mut lab, Some(&agent), vault_place(), items));
    let keys: Vec<RowKey> = decode(&output);
    let rows = lab.rows();
    let evidence: RecordBody = read(&rows, &keys[0]);
    let belief: ClaimBody = read(&rows, &keys[2]);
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
    let items = vec![record([4], "arrival"), entity([2], "Changed")];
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
    let mut newer = claim(subject.clone(), [2], "Porto");
    newer["replaces"] = json!({"item": 0});
    newer["written_from"] = json!([{"key": key}]);
    let items = vec![
        json!({"state_claim": claim(subject, [1], "Lisbon")}),
        json!({"supersede_claim": newer}),
        json!({"withdraw_claim": {"claim": {"item": 1}}}),
    ];
    let (keys, _) = applied(&mut lab, items);
    assert_eq!(keys[1], keys[2]);
    let rows = lab.rows();
    let old: ClaimBody = read(&rows, &keys[0]);
    let new: ClaimBody = read(&rows, &keys[1]);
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
    for items in [vec![], vec![entity([1], "Ana"); 257]] {
        let refusal = refused(commit(&mut lab, OWNER, vault_place(), items));
        assert_eq!(refusal.word, words::INPUT_UNREADABLE);
        assert!(refusal.why.contains("256"), "{refusal}");
    }
}

#[test]
fn cm9_fix_hold_empty_origin_entities_records_and_claims_get_distinct_keys() {
    let mut lab = Lab::rooted();
    let mut replacement = claim(json!({"item": 1}), [], "Bergen");
    replacement["replaces"] = json!({"item": 7});

    let items = vec![
        entity([], "Ana"),
        entity([], "Bo"),
        edge(1),
        record([], "first arrival"),
        record([], "second arrival"),
        json!({"state_claim": claim(json!({"item": 0}), [], "Lisbon")}),
        json!({"state_claim": claim(json!({"item": 0}), [], "Madrid")}),
        json!({"state_claim": claim(json!({"item": 1}), [], "Oslo")}),
        json!({"supersede_claim": replacement}),
    ];

    let (keys, receipt) = applied(&mut lab, items);
    assert_eq!(keys.len(), 9);

    let rows = lab.rows();
    let act_origin = receipt.id.0.to_stored();
    assert_ne!(keys[0], keys[1]);
    let single_verb_entity = entity_key(entity_id(&KIND_CONTACT, &act_origin));
    assert_ne!(keys[0], single_verb_entity);
    assert_ne!(keys[1], single_verb_entity);
    let ana = entity_of(&keys[0]);
    let bo = entity_of(&keys[1]);
    assert_ne!(ana, bo);
    assert_eq!(read::<EntityBody>(&rows, &keys[0]).label, "Ana");
    assert_eq!(read::<EntityBody>(&rows, &keys[1]).label, "Bo");

    assert_eq!(keys[2], edge_key(ana, bo, &KNOWS));
    let link: EdgeBody = read(&rows, &keys[2]);
    assert_eq!((link.from, link.to), (ana, bo));

    assert_ne!(keys[3], keys[4]);
    let single_verb_record = record_key(record_id(&KIND_RECORD, &act_origin));
    assert_ne!(keys[3], single_verb_record);
    assert_ne!(keys[4], single_verb_record);
    assert_eq!(read::<RecordBody>(&rows, &keys[3]).text, "first arrival");
    assert_eq!(read::<RecordBody>(&rows, &keys[4]).text, "second arrival");

    assert_ne!(keys[5], keys[6]);
    let single_verb_claim = claim_key(ana, claim_id(ana, &LIVES_IN, &act_origin));
    assert_ne!(keys[5], single_verb_claim);
    assert_ne!(keys[6], single_verb_claim);
    for (key, city) in [(&keys[5], "Lisbon"), (&keys[6], "Madrid")] {
        let claim: ClaimBody = read(&rows, key);
        assert_eq!(claim.subject, ana);
        assert_eq!(claim.value, city);
        assert_eq!(claim.belief, BeliefState::Believed);
    }
    assert_ne!(keys[7], keys[8]);
    let (old_subject, old_id) = claim_of_key(&keys[7]).unwrap();
    let (new_subject, new_id) = claim_of_key(&keys[8]).unwrap();
    assert_eq!(old_subject, bo);
    assert_eq!(new_subject, bo);
    assert_ne!(old_id, new_id);
    let superseded: ClaimBody = read(&rows, &keys[7]);
    let current: ClaimBody = read(&rows, &keys[8]);
    assert_eq!(superseded.value, "Oslo");
    assert_eq!(superseded.belief, BeliefState::Replaced);
    assert_eq!(superseded.replaced_by, Some(new_id));
    assert_eq!(current.value, "Bergen");
    assert_eq!(current.belief, BeliefState::Believed);
    assert_eq!(current.supersedes, Some(old_id));
}

#[test]
fn cm9_fix_hold_explicit_non_empty_origin_stays_unchanged() {
    let mut lab = Lab::rooted();
    let mut newer = claim(json!({"item": 0}), [44], "Porto");
    newer["replaces"] = json!({"item": 2});
    let items = vec![
        entity([11], "Ana"),
        record([22], "arrival"),
        json!({"state_claim": claim(json!({"item": 0}), [33], "Lisbon")}),
        json!({"supersede_claim": newer}),
    ];
    let (keys, _) = applied(&mut lab, items);

    let ana = entity_id(&KIND_CONTACT, &[11]);
    let expected = [
        entity_key(ana),
        record_key(record_id(&KIND_RECORD, &[22])),
        claim_key(ana, claim_id(ana, &LIVES_IN, &[33])),
        claim_key(ana, claim_id(ana, &LIVES_IN, &[44])),
    ];
    assert_eq!(keys, expected);

    let rows = lab.rows();
    assert_eq!(read::<EntityBody>(&rows, &keys[0]).label, "Ana");
    assert_eq!(read::<RecordBody>(&rows, &keys[1]).text, "arrival");
    let old: ClaimBody = read(&rows, &keys[2]);
    let new: ClaimBody = read(&rows, &keys[3]);
    assert_eq!(old.belief, BeliefState::Replaced);
    assert_eq!(old.value, "Lisbon");
    assert_eq!(new.belief, BeliefState::Believed);
    assert_eq!(new.value, "Porto");
}
