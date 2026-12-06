//! The old CLAIM body, read from bytes laid out as the old encoder lays them out, with the ids of the old tests
//! (crates/oneiron/src/claim/tests.rs: `world_value_must_be_16_byte_binary`, `claim_subject_decode_pins_both_encodings`,
//! `corpus_id_in_opaque_scope_does_not_change_project_stamp`). The facet id is a stand-in: the old tests derived it.

use rmpv::Value;

use crate::{
    CEILINGS, ImportRefusal, OldApproval, OldClaimSubject, OldConfidenceBand, OldEntityId, OldLifecycle,
    decode_old_claim_body,
};

const SUBJECT: [u8; 16] = [0x60; 16];
const WORLD: [u8; 16] = [0x5A; 16];
const FACET: [u8; 16] = [0x61; 16];

fn id(bytes: [u8; 16]) -> OldEntityId {
    OldEntityId::from_bytes(bytes).unwrap()
}

/// The entries of an old body in the old encoder's order; `edit` changes them before they are written.
fn body(edit: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    let binary = |bytes: &[u8]| Value::Binary(bytes.to_vec());
    let mut entries = vec![
        (Value::from("pred"), Value::from("profile.name")),
        (Value::from("val"), Value::from("x")),
        (Value::from("conf"), Value::F32(1.0)),
        (Value::from("worldId"), binary(&WORLD)),
        (Value::from("scopeRelationshipId"), Value::from("all")),
        (Value::from("subj"), binary(&SUBJECT)),
        (Value::from("appr"), Value::from("auto")),
        (Value::from("life"), Value::from("active")),
        (Value::from("scopeFacetId"), binary(&FACET)),
        (Value::from("scopeProjectId"), binary(&OldEntityId::DEFAULT_PROJECT.0)),
        (Value::from("scopeVersion"), Value::from(2_u64)),
        (Value::from("confBand"), Value::from("certain")),
        (Value::from("confBasis"), Value::from("deterministic_fallback")),
    ];
    edit(&mut entries);
    let mut out = Vec::new();
    rmpv::encode::write_value(&mut out, &Value::Map(entries)).unwrap();
    out
}

fn set(entries: &mut [(Value, Value)], key: &str, value: Value) {
    entries.iter_mut().find(|(k, _)| k.as_str() == Some(key)).unwrap().1 = value;
}

fn without(entries: &mut Vec<(Value, Value)>, key: &str) {
    entries.retain(|(k, _)| k.as_str() != Some(key));
}

fn refused(bytes: &[u8]) -> &'static str {
    match decode_old_claim_body(bytes) {
        Err(ImportRefusal::OldBodyRefused { body: "claim", reason }) => reason,
        other => panic!("not refused as an old claim body: {other:?}"),
    }
}

#[test]
fn an_old_claim_body_reads_with_its_four_stamps() {
    let read = decode_old_claim_body(&body(|_| {})).unwrap();
    assert_eq!(read.predicate, "profile.name");
    assert_eq!(read.subject, OldClaimSubject::Entity(id(SUBJECT)));
    assert_eq!(read.value, Value::from("x"));
    assert_eq!((read.confidence, read.confidence_band), (1.0, OldConfidenceBand::Certain));
    assert_eq!((read.approval, read.lifecycle), (OldApproval::Auto, OldLifecycle::Active));
    assert_eq!(read.world, Some(id(WORLD)));
    assert_eq!(read.relationships, None, "`all`");
    assert_eq!(read.scope_facet, id(FACET));
    assert_eq!(read.scope_project, OldEntityId::DEFAULT_PROJECT);
    assert!(!read.stale);
}

#[test]
fn world_value_must_be_16_byte_binary() {
    let base = body(|e| set(e, "worldId", Value::Binary(OldEntityId::BASE_WORLD.0.to_vec())));
    assert_eq!(decode_old_claim_body(&base).unwrap().world, None, "the reserved base id is base reality");
    assert_eq!(refused(&body(|e| set(e, "worldId", Value::from("base")))), "scope id must be binary");
    assert_eq!(refused(&body(|e| without(e, "worldId"))), "missing worldId");
    assert_eq!(refused(&body(|e| set(e, "worldId", Value::Binary(vec![0x5A; 15])))), "scope id must be 16 bytes");
    assert_eq!(refused(&body(|e| set(e, "worldId", Value::Binary(vec![0; 16])))), "invalid scope id");
}

#[test]
fn every_stamp_and_the_scope_version_are_required() {
    for key in ["scopeFacetId", "scopeProjectId", "scopeRelationshipId", "scopeVersion"] {
        refused(&body(|e| without(e, key)));
    }
    refused(&body(|e| set(e, "scopeVersion", Value::from(1_u64))));
    refused(&body(|e| set(e, "scopeProjectId", Value::Binary(vec![0xFF; 16]))));
}

#[test]
fn the_relationship_stamp_keeps_all_the_empty_set_and_named_ids_apart() {
    let ids = |list: &[[u8; 16]]| Value::Array(list.iter().map(|bytes| Value::Binary(bytes.to_vec())).collect());
    let empty = decode_old_claim_body(&body(|e| set(e, "scopeRelationshipId", ids(&[])))).unwrap();
    assert_eq!(empty.relationships, Some(vec![]), "`[]` is nobody, not `all`");
    let named = decode_old_claim_body(&body(|e| set(e, "scopeRelationshipId", ids(&[[0x72; 16], [0x71; 16], [0x72; 16]]))));
    assert_eq!(named.unwrap().relationships, Some(vec![id([0x71; 16]), id([0x72; 16])]), "sorted, each once");
    assert_eq!(refused(&body(|e| set(e, "scopeRelationshipId", Value::from("none")))), "invalid relationship scope");
}

#[test]
fn claim_subject_decode_pins_both_encodings() {
    let mut edge_ref = [0x22_u8; 16].to_vec();
    edge_ref.push(9); // mentions
    edge_ref.extend_from_slice(&[0x33; 16]);
    let read = decode_old_claim_body(&body(|e| set(e, "subj", Value::Binary(edge_ref.clone())))).unwrap();
    assert_eq!(read.subject, OldClaimSubject::Edge { source: id([0x22; 16]), kind: 9, target: id([0x33; 16]) });
    assert_eq!(crate::OLD_EDGE_KINDS[9], "mentions");
    refused(&body(|e| set(e, "subj", Value::Binary(vec![0x44; 17]))));
    let mut bad_kind = edge_ref;
    bad_kind[16] = 200;
    refused(&body(|e| set(e, "subj", Value::Binary(bad_kind))));
    refused(&body(|e| set(e, "subj", Value::Binary(vec![0; 16]))));
}

#[test]
fn a_key_twice_an_unknown_key_or_bytes_after_the_map_are_refused() {
    assert_eq!(refused(&body(|e| e.push((Value::from("pred"), Value::from("profile.other"))))), "duplicate body key");
    refused(&body(|e| e.push((Value::from("made_up_key"), Value::from(1)))));
    let mut trailing = body(|_| {});
    trailing.push(0xC0);
    assert_eq!(refused(&trailing), "trailing bytes after body map");
    refused(&[0x92, 0x01, 0x02]);
}

#[test]
fn corpus_id_in_opaque_scope_does_not_change_project_stamp() {
    let project = [0x72; 16];
    let scope = Value::Map(vec![
        (Value::from("corpus_id"), Value::Array(vec![Value::Nil])),
        (Value::from("unknown_future_key"), Value::from("opaque")),
    ]);
    let read = decode_old_claim_body(&body(|e| {
        set(e, "scopeProjectId", Value::Binary(project.to_vec()));
        e.push((Value::from("scope"), scope.clone()));
    }))
    .unwrap();
    assert_eq!(read.scope_project, id(project));
    assert_eq!(read.scope, Some(scope));
}

#[test]
fn a_recognized_scope_entry_twice_or_malformed_is_refused() {
    let with_scope = |entries: Vec<(Value, Value)>| body(|e| e.push((Value::from("scope"), Value::Map(entries))));
    let hex = Value::from("71717171717171717171717171717171");
    assert!(decode_old_claim_body(&with_scope(vec![(Value::from("facetRef"), hex.clone())])).is_ok());
    refused(&with_scope(vec![(Value::from("facet"), hex.clone()), (Value::from("facet_ref"), hex.clone())]));
    refused(&with_scope(vec![(Value::from("scopeProjectId"), Value::from("not hex"))]));
    let principal = Value::Binary(vec![0x73; 16]);
    refused(&with_scope(vec![(Value::from("principal"), principal.clone()), (Value::from("principal"), principal)]));
    refused(&with_scope(vec![(Value::from("principal"), Value::from("73737373737373737373737373737373"))]));
}

#[test]
fn the_predicate_grammar_holds_and_the_reserved_namespaces_read() {
    for good in ["profile.name", "edge.provenance", "skill.a1_b", "a.b.c"] {
        decode_old_claim_body(&body(|e| set(e, "pred", Value::from(good)))).unwrap();
    }
    let long = format!("a.{}", "b".repeat(127));
    for bad in ["profile", "Profile.name", "profile..name", "profile.1name", "", long.as_str()] {
        refused(&body(|e| set(e, "pred", Value::from(bad))));
    }
}

#[test]
fn an_oversized_body_is_refused_before_it_is_decoded() {
    let big = body(|e| set(e, "val", Value::Binary(vec![0; CEILINGS.body_bytes as usize])));
    assert!(matches!(decode_old_claim_body(&big), Err(ImportRefusal::OverCeiling { .. })));
}
