//! The old Grant body, read from bytes laid out as the old encoder (`encode_body` of
//! crates/oneiron/src/access_grant/codec.rs) lays them out, with made-up ids.

use rmpv::Value;

use crate::{ImportRefusal, OldAxis, OldEntityId, OldGrantScope, OldGrantStatus, decode_old_grant_body};

const PRINCIPAL: &str = "60606060606060606060606060606060";
const SPACE: &str = "61616161616161616161616161616161";
const WORLD: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

fn map(entries: &[(&str, Value)]) -> Value {
    Value::Map(entries.iter().map(|(key, value)| (Value::from(*key), value.clone())).collect())
}

fn authority_scope() -> Value {
    map(&[
        ("worlds", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![Value::from(WORLD)]))])),
        ("facets", map(&[("kind", Value::from("all"))])),
        ("bands", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![Value::from(3)]))])),
        ("audience", map(&[("kind", Value::from("bottom"))])),
        ("verbs", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![Value::from("read")]))])),
        ("sensitivity", map(&[("kind", Value::from("at_most")), ("value", Value::from("private"))])),
    ])
}

/// The entries of a live, active messages Grant in the old encoder's order; `edit` changes them.
fn grant(edit: impl FnOnce(&mut Vec<(Value, Value)>)) -> Vec<u8> {
    let Value::Map(mut entries) = map(&[
        ("schema_version", Value::from(5)),
        ("principal_ref", Value::from(PRINCIPAL)),
        ("scope", map(&[("kind", Value::from("messages")), ("space_ref", Value::from(SPACE))])),
        ("authority_scope", authority_scope()),
        ("capability", Value::from("messages.read")),
        ("status", Value::from("active")),
        ("created_at", Value::from(1_700_000_000_u64)),
        ("revoked_at", Value::Nil),
        ("expires_at", Value::Nil),
        ("companion_bounds", Value::Nil),
        ("witness_read_history", Value::Nil),
    ]) else {
        unreachable!()
    };
    edit(&mut entries);
    let mut out = Vec::new();
    rmpv::encode::write_value(&mut out, &Value::Map(entries)).unwrap();
    out
}

fn set(entries: &mut [(Value, Value)], key: &str, value: Value) {
    entries.iter_mut().find(|(k, _)| k.as_str() == Some(key)).unwrap().1 = value;
}

fn refused(bytes: &[u8]) -> &'static str {
    match decode_old_grant_body(bytes) {
        Err(ImportRefusal::OldBodyRefused { body: "Grant", reason }) => reason,
        other => panic!("not refused as an old Grant body: {other:?}"),
    }
}

fn hex_id(text: &str) -> OldEntityId {
    OldEntityId::from_hex_any_case(text).unwrap()
}

#[test]
fn a_live_old_grant_reads_with_its_six_axis_scope() {
    let read = decode_old_grant_body(&grant(|_| {})).unwrap();
    assert_eq!(read.principal, Some(hex_id(PRINCIPAL)));
    assert_eq!(read.scope, OldGrantScope::Messages { space: hex_id(SPACE) });
    assert_eq!((read.capability, read.status), ("messages.read", OldGrantStatus::Active));
    assert_eq!(read.authority_scope.worlds, OldAxis::Some(vec![hex_id(WORLD)]));
    assert_eq!(read.authority_scope.facets, OldAxis::All);
    assert_eq!(read.authority_scope.bands, OldAxis::Some(vec![3]));
    assert_eq!(read.authority_scope.audience, OldAxis::Bottom);
    assert_eq!(read.authority_scope.sensitivity, Some("private"));
}

// An erased principal must not come back as a live holder of the grant.
#[test]
fn an_erased_principal_reads_as_inert_history() {
    let read = decode_old_grant_body(&grant(|e| set(e, "principal_ref", Value::from("erased")))).unwrap();
    assert_eq!(read.principal, None);
    // An erased body still pairs its scope and capability.
    refused(&grant(|e| {
        set(e, "principal_ref", Value::from("erased"));
        set(e, "capability", Value::from("summaries.read"));
    }));
}

#[test]
fn the_eleven_keys_are_each_required_once_and_no_other() {
    refused(&grant(|e| e.retain(|(k, _)| k.as_str() != Some("witness_read_history"))));
    refused(&grant(|e| e.push((Value::from("made_up_key"), Value::Nil))));
    refused(&grant(|e| e.push((Value::from("status"), Value::from("active")))));
    assert_eq!(refused(&grant(|e| set(e, "schema_version", Value::from(4)))), "schema_version is not 5");
    let mut trailing = grant(|_| {});
    trailing.push(0xC0);
    refused(&trailing);
}

#[test]
fn each_scope_kind_holds_its_own_keys_and_its_capability() {
    assert_eq!(
        refused(&grant(|e| set(e, "capability", Value::from("summaries.read")))),
        "scope and capability are not a matched pair"
    );
    refused(&grant(|e| {
        set(e, "scope", map(&[("kind", Value::from("messages")), ("space_ref", Value::from(SPACE)), ("rung", Value::from("full"))]))
    }));
    refused(&grant(|e| set(e, "scope", map(&[("kind", Value::from("made_up")), ("space_ref", Value::from(SPACE))]))));
    let calendar = |rung: &str| {
        grant(|e| {
            set(e, "scope", map(&[("kind", Value::from("calendar")), ("calendar_ref", Value::from(SPACE)), ("rung", Value::from(rung))]));
            set(e, "capability", Value::from("calendar.disclosure_read"));
        })
    };
    assert!(decode_old_grant_body(&calendar("busy")).is_ok());
    refused(&calendar("everything"));
    let diary = |left: &str, right: &str| {
        grant(|e| {
            set(e, "scope", map(&[("kind", Value::from("diary_coreference")), ("left_ref", Value::from(left)), ("right_ref", Value::from(right))]));
            set(e, "capability", Value::from("diary_coreference.read"));
        })
    };
    assert!(decode_old_grant_body(&diary(SPACE, WORLD.replace('5', "7").as_str())).is_ok());
    refused(&diary(SPACE, SPACE));
    let brief = |name: &str, worlds: Vec<Value>| {
        grant(|e| {
            set(e, "scope", map(&[
                ("kind", Value::from("shared_brief")),
                ("brief_ref", Value::from(name)),
                ("world_refs", Value::Array(worlds)),
                ("facet_refs", Value::Array(vec![])),
                ("include_unscoped", Value::Boolean(false)),
            ]));
            set(e, "capability", Value::from("brief.share.read"));
        })
    };
    assert!(decode_old_grant_body(&brief("made-up-brief", vec![Value::from(WORLD)])).is_ok());
    refused(&brief("  ", vec![]));
    refused(&brief("made-up-brief", vec![Value::from(WORLD), Value::from(WORLD.to_uppercase())]));
}

#[test]
fn status_revoked_at_and_expires_at_must_agree() {
    refused(&grant(|e| set(e, "revoked_at", Value::from(1_700_000_001_u64))));
    let revoked = |at: u64| {
        grant(|e| {
            set(e, "status", Value::from("revoked"));
            set(e, "revoked_at", Value::from(at));
        })
    };
    assert!(decode_old_grant_body(&revoked(1_700_000_000)).is_ok());
    refused(&revoked(1_699_999_999));
    refused(&grant(|e| set(e, "status", Value::from("expired"))));
    refused(&grant(|e| set(e, "expires_at", Value::from(1_000_u64))));
    refused(&grant(|e| {
        set(e, "companion_bounds", map(&[("issuer_slip", Value::from("made-up-slip")), ("ceiling", authority_scope())]))
    }));
}

#[test]
fn the_six_axis_scope_reads_as_its_serde_form_read_it() {
    let with_scope = |scope: Value| grant(|e| set(e, "authority_scope", scope));
    let read = decode_old_grant_body(&with_scope(map(&[]))).unwrap().authority_scope;
    assert_eq!((read.worlds, read.sensitivity), (OldAxis::Bottom, None), "a missing axis denies");
    let empty_some = map(&[("verbs", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![]))]))]);
    assert_eq!(decode_old_grant_body(&with_scope(empty_some)).unwrap().authority_scope.verbs, OldAxis::Bottom);
    let all = map(&[("sensitivity", map(&[("kind", Value::from("all"))]))]);
    assert_eq!(decode_old_grant_body(&with_scope(all)).unwrap().authority_scope.sensitivity, Some("restricted"));
    refused(&with_scope(map(&[("made_up_axis", map(&[("kind", Value::from("all"))]))])));
    let upper = map(&[("worlds", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![Value::from(WORLD.to_uppercase())]))]))]);
    refused(&with_scope(upper));
    refused(&with_scope(map(&[("bands", map(&[("kind", Value::from("some")), ("values", Value::Array(vec![Value::from(300)]))]))])));
    refused(&with_scope(map(&[("worlds", map(&[("kind", Value::from("all")), ("values", Value::Array(vec![]))]))])));
}
