//! Schema 5 of the old access_grant/codec.rs.
use crate::msgpack_tests::{Fields, bytes, changed, map, requires_one_complete_body, refused};
use crate::{ImportRefusal, OldAxis, OldEntityId, OldGrantBody, OldGrantScope, OldGrantStatus, decode_old_grant_body};
use rmpv::Value::{self, Array, Nil};

const PRINCIPAL: &str = "60606060606060606060606060606060";
const SPACE: &str = "61616161616161616161616161616161";
const WORLD: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a";

fn some(values: Vec<Value>) -> Value {
    map([("kind", "some".into()), ("values", Array(values))])
}

fn authority_scope() -> Value {
    map([
        ("worlds", some(vec![WORLD.into()])),
        ("facets", map([("kind", "all".into())])),
        ("bands", some(vec![3.into()])),
        ("audience", map([("kind", "bottom".into())])),
        ("verbs", some(vec!["read".into()])),
        ("sensitivity", map([("kind", "at_most".into()), ("value", "private".into())])),
    ])
}

fn fields() -> Fields {
    vec![
        ("schema_version", 5.into()),
        ("principal_ref", PRINCIPAL.into()),
        ("scope", map([("kind", "messages".into()), ("space_ref", SPACE.into())])),
        ("authority_scope", authority_scope()),
        ("capability", "messages.read".into()),
        ("status", "active".into()),
        ("created_at", 1_700_000_000_u64.into()),
        ("revoked_at", Nil),
        ("expires_at", Nil),
        ("companion_bounds", Nil),
        ("witness_read_history", Nil),
    ]
}

fn grant<const N: usize>(edits: [(&'static str, Value); N]) -> Result<OldGrantBody, ImportRefusal> {
    decode_old_grant_body(&changed(fields(), edits))
}

#[test]
fn a_live_old_grant_reads_with_its_six_axis_scope() {
    let id = |text| OldEntityId::from_hex_any_case(text).unwrap();
    let read = grant([]).unwrap();
    assert_eq!(read.principal, Some(id(PRINCIPAL)));
    assert_eq!(read.scope, OldGrantScope::Messages { space: id(SPACE) });
    assert_eq!((read.capability, read.status), ("messages.read", OldGrantStatus::Active));
    let scope = read.authority_scope;
    assert_eq!(scope.worlds, OldAxis::Some(vec![id(WORLD)]));
    assert_eq!(scope.facets, OldAxis::All);
    assert_eq!(scope.bands, OldAxis::Some(vec![3]));
    assert_eq!(scope.audience, OldAxis::Bottom);
    assert_eq!(scope.verbs, OldAxis::Some(vec!["read".into()]));
    assert_eq!(scope.sensitivity, Some("private"));
}

#[test]
fn an_erased_principal_reads_as_inert_history() {
    let erased = ("principal_ref", Value::from("erased"));
    assert_eq!(grant([erased.clone()]).unwrap().principal, None);
    let mismatch = ("capability", Value::from("summaries.read"));
    for result in [grant([mismatch.clone()]), grant([erased, mismatch])] {
        assert_eq!(refused("Grant", result), "scope and capability are not a matched pair");
    }
}

#[test]
fn the_eleven_keys_are_each_required_once_and_no_other() {
    let invalid = |fields| refused("Grant", decode_old_grant_body(&bytes(fields)));
    for (i, field) in fields().into_iter().enumerate() {
        let mut body = fields();
        body.remove(i);
        invalid(body);
        let mut body = fields();
        body.push(field);
        invalid(body);
    }
    let mut body = fields();
    body.push(("made_up_key", Nil));
    invalid(body);
    assert_eq!(refused("Grant", grant([("schema_version", 4.into())])), "schema_version is not 5");
    requires_one_complete_body("Grant", fields(), decode_old_grant_body);
}

#[test]
fn each_scope_kind_holds_its_own_keys_and_its_capability() {
    let scoped = |scope, capability: &str| grant([("scope", scope), ("capability", capability.into())]);
    let calendar = |rung: &str| scoped(map([
        ("kind", "calendar".into()), ("calendar_ref", SPACE.into()), ("rung", rung.into()),
    ]), "calendar.disclosure_read");
    let diary = |right: &str| scoped(map([
        ("kind", "diary_coreference".into()), ("left_ref", SPACE.into()), ("right_ref", right.into()),
    ]), "diary_coreference.read");
    let brief = |name: &str, worlds| scoped(map([
        ("kind", "shared_brief".into()),
        ("brief_ref", name.into()),
        ("world_refs", Array(worlds)),
        ("facet_refs", Array(vec![])),
        ("include_unscoped", false.into()),
    ]), "brief.share.read");

    calendar("busy").unwrap();
    diary(&WORLD.replace('5', "7")).unwrap();
    brief("made-up-brief", vec![WORLD.into()]).unwrap();
    for bad in [
        grant([("scope", map([("kind", "messages".into()), ("space_ref", SPACE.into()), ("rung", "full".into())]))]),
        grant([("scope", map([("kind", "made_up".into()), ("space_ref", SPACE.into())]))]),
        calendar("everything"),
        diary(SPACE),
        brief("  ", vec![]),
        brief("made-up-brief", vec![WORLD.into(), WORLD.to_uppercase().into()]),
    ] {
        refused("Grant", bad);
    }
}

#[test]
fn status_revoked_at_and_expires_at_must_agree() {
    let revoked = |at: u64| grant([("status", "revoked".into()), ("revoked_at", at.into())]);
    assert_eq!(revoked(1_700_000_000).unwrap().status, OldGrantStatus::Revoked);
    for bad in [
        revoked(1_699_999_999),
        grant([("revoked_at", 1_700_000_001_u64.into())]),
        grant([("status", "expired".into())]),
        grant([("expires_at", 1_000_u64.into())]),
        grant([("companion_bounds", map([("issuer_slip", "made-up-slip".into()), ("ceiling", authority_scope())]))]),
    ] {
        refused("Grant", bad);
    }
}

#[test]
fn the_six_axis_scope_reads_as_its_serde_form_read_it() {
    let with = |scope| grant([("authority_scope", scope)]);
    let missing = with(map([])).unwrap().authority_scope;
    assert_eq!((missing.worlds, missing.sensitivity), (OldAxis::Bottom, None));
    let all = map([("kind", "all".into())]);
    let empty = with(map([("verbs", some(vec![]))])).unwrap();
    assert_eq!(empty.authority_scope.verbs, OldAxis::Bottom);
    let unlimited = with(map([("sensitivity", all.clone())])).unwrap();
    assert_eq!(unlimited.authority_scope.sensitivity, Some("restricted"));
    for bad in [
        ("made_up_axis", all),
        ("worlds", some(vec![WORLD.to_uppercase().into()])),
        ("bands", some(vec![300.into()])),
        ("worlds", map([("kind", "all".into()), ("values", Array(vec![]))])),
    ] {
        refused("Grant", with(map([bad])));
    }
}
