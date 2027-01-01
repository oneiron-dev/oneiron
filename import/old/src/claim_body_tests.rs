//! Claim wire fixtures from the old crates/oneiron/src/claim/tests.rs.
use crate::msgpack_tests::{Fields, bytes, changed, map, requires_one_complete_body, refused};
use crate::{
    ImportRefusal, OldApproval, OldClaimBody, OldClaimSubject, OldConfidenceBand, OldEntityId,
    OldLifecycle, decode_old_claim_body,
};
use rmpv::Value::{self, Array, Binary};

fn id(byte: u8) -> OldEntityId {
    OldEntityId::from_bytes([byte; 16]).unwrap()
}

fn fields() -> Fields {
    vec![
        ("pred", "profile.name".into()),
        ("val", "x".into()),
        ("conf", Value::F32(1.0)),
        ("worldId", Binary(vec![0x5A; 16])),
        ("scopeRelationshipId", "all".into()),
        ("subj", Binary(vec![0x60; 16])),
        ("appr", "auto".into()),
        ("life", "active".into()),
        ("scopeFacetId", Binary(vec![0x61; 16])),
        ("scopeProjectId", Binary(OldEntityId::DEFAULT_PROJECT.0.to_vec())),
        ("scopeVersion", 2_u64.into()),
        ("confBand", "certain".into()),
        ("confBasis", "deterministic_fallback".into()),
    ]
}

fn claim(field: &'static str, value: Value) -> Result<OldClaimBody, ImportRefusal> {
    decode_old_claim_body(&changed(fields(), [(field, value)]))
}

#[test]
fn an_old_claim_body_reads_with_its_four_stamps() {
    let read = decode_old_claim_body(&bytes(fields())).unwrap();
    assert_eq!(read.predicate, "profile.name");
    assert_eq!(read.subject, OldClaimSubject::Entity(id(0x60)));
    assert_eq!(read.value, Value::from("x"));
    assert_eq!((read.confidence, read.confidence_band), (1.0, OldConfidenceBand::Certain));
    assert_eq!((read.approval, read.lifecycle), (OldApproval::Auto, OldLifecycle::Active));
    assert_eq!(read.world, Some(id(0x5A)));
    assert_eq!(read.relationships, None);
    assert_eq!(read.scope_facet, id(0x61));
    assert_eq!(read.scope_project, OldEntityId::DEFAULT_PROJECT);
    assert!(!read.stale);
}

#[test]
fn every_stamp_and_the_scope_version_are_required() {
    for key in ["worldId", "scopeFacetId", "scopeProjectId", "scopeRelationshipId", "scopeVersion"] {
        let mut body = fields();
        body.retain(|f| f.0 != key);
        let why = refused("claim", decode_old_claim_body(&bytes(body)));
        if key == "worldId" {
            assert_eq!(why, "missing worldId");
        }
    }
    let world = |v| claim("worldId", v);
    assert_eq!(world(Binary(OldEntityId::BASE_WORLD.0.to_vec())).unwrap().world, None);
    for (value, reason) in [
        ("base".into(), "scope id must be binary"),
        (Binary(vec![0x5A; 15]), "scope id must be 16 bytes"),
        (Binary(vec![0; 16]), "invalid scope id"),
    ] {
        assert_eq!(refused("claim", world(value)), reason);
    }
    refused("claim", claim("scopeVersion", 1_u64.into()));
    refused("claim", claim("scopeProjectId", Binary(vec![0xFF; 16])));
}

#[test]
fn the_relationship_stamp_keeps_all_the_empty_set_and_named_ids_apart() {
    let read = |value| claim("scopeRelationshipId", value);
    assert_eq!(read(Array(vec![])).unwrap().relationships, Some(vec![]));
    let members = [0x72, 0x71, 0x72].map(|b| Binary(vec![b; 16]));
    assert_eq!(read(Array(members.into())).unwrap().relationships, Some(vec![id(0x71), id(0x72)]));
    assert_eq!(refused("claim", read("none".into())), "invalid relationship scope");
}

#[test]
fn claim_subject_decode_pins_both_encodings() {
    let subject = |bytes| claim("subj", Binary(bytes));
    let edge = |kind| [&[0x22; 16][..], &[kind], &[0x33; 16]].concat();
    assert_eq!(subject(edge(9)).unwrap().subject, OldClaimSubject::Edge { source: id(0x22), kind: 9, target: id(0x33) });
    assert_eq!(crate::OLD_EDGE_KINDS[9], "mentions");
    for bad in [vec![0x44; 17], edge(200), vec![0; 16]] {
        refused("claim", subject(bad));
    }
}

#[test]
fn a_key_twice_an_unknown_key_or_bytes_after_the_map_are_refused() {
    let extra = |item| {
        let mut body = fields();
        body.push(item);
        refused("claim", decode_old_claim_body(&bytes(body)))
    };
    assert_eq!(extra(("pred", "profile.other".into())), "duplicate body key");
    extra(("made_up_key", 1.into()));
    requires_one_complete_body("claim", fields(), decode_old_claim_body);
    refused("claim", decode_old_claim_body(&[0x92, 0x01, 0x02]));
}

#[test]
fn a_recognized_scope_entry_twice_or_malformed_is_refused() {
    let scoped = |entries| {
        let mut body = fields();
        body.push(("scope", map(entries)));
        decode_old_claim_body(&bytes(body))
    };
    let hex = Value::from("71717171717171717171717171717171");
    scoped(vec![("facetRef", hex.clone())]).unwrap();
    let principal = Binary(vec![0x73; 16]);
    for bad in [
        vec![("facet", hex.clone()), ("facet_ref", hex)],
        vec![("scopeProjectId", "not hex".into())],
        vec![("principal", principal.clone()), ("principal", principal)],
        vec![("principal", "73737373737373737373737373737373".into())],
    ] {
        refused("claim", scoped(bad));
    }
}

#[test]
fn the_predicate_grammar_holds_and_the_reserved_namespaces_read() {
    for good in ["profile.name", "edge.provenance", "skill.a1_b", "a.b.c"] {
        claim("pred", good.into()).unwrap();
    }
    let long = format!("a.{}", "b".repeat(127));
    for bad in ["profile", "Profile.name", "profile..name", "profile.1name", "", &long] {
        refused("claim", claim("pred", bad.into()));
    }
}
