//! Pure unit tests, property tests, and declaration pin for `pack-feedback`.

use crate::check::{
    DEFAULT_GLOBAL_HOST, DEFAULT_LIST_LIMIT, GLOBAL_PATH, GLOBAL_SCHEMA, MAX_CATEGORY_BYTES,
    MAX_CLIENT_VERSION_BYTES, MAX_CONTEXT_BYTES, MAX_GLOBAL_BODY_BYTES, MAX_HOST_BYTES,
    MAX_LIST_LIMIT, MAX_LOCAL_BODY_BYTES, MAX_ORIGIN_BYTES, MAX_TAG_BYTES, MAX_TAGS,
    MAX_TITLE_BYTES, MIN_LIST_LIMIT, build_anonymous_payload, build_global_request_frame,
    clamp_limit, decode_cursor, encode_cursor, resolve_global_host, validate_bare_host,
    validate_global_args, validate_local_args,
};
use crate::forms::{GlobalArgs, LocalArgs};
use crate::{PACK, VERSION, body, declaration, keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::secret::{RequestClass, RequestShape};
use core_pack_api::decls::setting::{CompareRule, Loss, PlaceKind, SetBy, Value};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{DocumentForm, ReaderRule, Shape, WrittenApart};
use core_pack_api::{Access, CompiledBody, Reach, Undo};
use proptest::prelude::*;
use serde_json::Value as JsonValue;
use std::collections::BTreeSet;

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 39bf9fe6edac43d90600baf8a5aba0e4d7eb5bb40512a74164fab7ccfd6b077e",
    );
}

#[test]
fn declaration_shape_act_power_settings_and_presets() {
    let d = declaration();
    assert_eq!(d.name, PACK);
    assert_eq!(d.version, VERSION);
    assert_eq!(body().pin(), d.pin());

    // Kinds: indexed text entity `feedback.item` + place-readable `feedback.global_sent`, both_stand.
    let item = d.kinds.iter().find(|k| k.name == kinds::ITEM).unwrap();
    assert_eq!(
        item.shape,
        Shape::Entity {
            document: Some(DocumentForm::Text)
        }
    );
    assert!(item.indexed.words && item.indexed.vector && !item.indexed.graph);
    assert_eq!(item.written_apart, WrittenApart::BothStand);

    let sent = d
        .kinds
        .iter()
        .find(|k| k.name == kinds::GLOBAL_SENT)
        .unwrap();
    assert_eq!(sent.shape, Shape::Table);
    assert_eq!(sent.readers, ReaderRule::AnyoneInThePlace);
    assert_eq!(sent.written_apart, WrittenApart::BothStand);

    // Shut risky act power `feedback.power.global` shipped in no role preset.
    assert_eq!(d.act_powers.len(), 1);
    let ap = &d.act_powers[0];
    assert_eq!(ap.verb, verbs::GLOBAL);
    assert_eq!(ap.power.as_str(), "feedback.power.global");
    assert!(ap.risky);
    assert_eq!(ap.loss, Some(Loss::SecretLeaving));

    let preset_roles: BTreeSet<_> = d
        .words
        .role_presets
        .iter()
        .map(|p| p.role.clone())
        .collect();
    assert_eq!(
        preset_roles,
        BTreeSet::from([roles::MEMBER, roles::DELEGATE, roles::ADMIN])
    );
    for preset in &d.words.role_presets {
        assert_eq!(preset.powers, vec![verbs::LOCAL, verbs::LIST, verbs::READ]);
        assert!(!preset.powers.contains(&verbs::GLOBAL));
        assert!(!preset.powers.contains(&ap.power));
    }

    // Verbs: local keeps `Undo::Unstated`; global uses `OUTBOUND_SEND` + `Undo::OneWay`.
    let local_verb = d.verbs.iter().find(|v| v.name == verbs::LOCAL).unwrap();
    assert_eq!(
        local_verb.access,
        Access::Write {
            class: classes::REVERSIBLE_WORK,
            undo: Undo::Unstated,
        }
    );
    let global_verb = d.verbs.iter().find(|v| v.name == verbs::GLOBAL).unwrap();
    assert_eq!(
        global_verb.access,
        Access::Write {
            class: classes::OUTBOUND_SEND,
            undo: Undo::OneWay,
        }
    );

    // Vault-only risky Settings.
    let host_key = d.keys.iter().find(|k| k.name == keys::GLOBAL_HOST).unwrap();
    assert_eq!(host_key.default, Value::Text(String::new()));
    assert_eq!(host_key.rule, CompareRule::NotComparable);
    assert_eq!(host_key.places, vec![PlaceKind::Vault]);
    assert_eq!(host_key.set_by, SetBy::Risky);

    let enabled_key = d
        .keys
        .iter()
        .find(|k| k.name == keys::GLOBAL_ENABLED)
        .unwrap();
    assert_eq!(enabled_key.default, Value::Bool(true));
    assert_eq!(enabled_key.strictest, Value::Bool(false));
    assert_eq!(enabled_key.rule, CompareRule::FalseIsStricter);
    assert_eq!(enabled_key.places, vec![PlaceKind::Vault]);
    assert_eq!(enabled_key.set_by, SetBy::Risky);

    // Standard non-awaited journaled `Reach::EffectOutside` port & request shapes.
    assert_eq!(d.ports_offered.len(), 1);
    assert_eq!(d.ports_offered[0].name, ports::ENDPOINT);
    let send_op = d.ports_offered[0]
        .operation(&ports::SEND)
        .expect("feedback.endpoint.send declared");
    assert_eq!(send_op.reach, Reach::EffectOutside);
    assert!(!send_op.is_awaited_send());
    assert_eq!(
        d.requests.shapes,
        vec![
            RequestShape {
                host: DEFAULT_GLOBAL_HOST.into(),
                method: "POST".into(),
                path: GLOBAL_PATH.into(),
                class: RequestClass::Send,
            },
            RequestShape::at_the_host_a_setting_names(
                &keys::GLOBAL_HOST,
                "POST",
                GLOBAL_PATH,
                RequestClass::Send,
            ),
        ]
    );
    assert_eq!(d.words.error_words, words::ERRORS.to_vec());
}

#[test]
fn local_and_global_validation_bounds() {
    let ok_local = LocalArgs {
        category: " bug ".into(),
        title: " Crash on save ".into(),
        body: " Steps to reproduce ".into(),
        tags: vec![" ui ".into(), "urgent".into()],
        context: Some("x".repeat(MAX_CONTEXT_BYTES)),
        origin: Some(" ticket-1 ".into()),
    };
    let checked = validate_local_args(ok_local.clone()).unwrap();
    assert_eq!(checked.category, "bug");
    assert_eq!(checked.title, "Crash on save");
    assert_eq!(checked.body, "Steps to reproduce");
    assert_eq!(checked.tags, vec!["ui", "urgent"]);
    assert_eq!(checked.origin.as_deref(), Some("ticket-1"));

    // Empty/whitespace and upper bounds on LocalArgs.
    assert!(
        validate_local_args(LocalArgs {
            category: "   ".into(),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            category: "a".repeat(MAX_CATEGORY_BYTES + 1),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            title: "t".repeat(MAX_TITLE_BYTES + 1),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            body: "b".repeat(MAX_LOCAL_BODY_BYTES + 1),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            tags: (0..=MAX_TAGS).map(|i| format!("t{i}")).collect(),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            tags: vec![" ".into()],
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            tags: vec!["x".repeat(MAX_TAG_BYTES + 1)],
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            context: Some("c".repeat(MAX_CONTEXT_BYTES + 1)),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            origin: Some("  ".into()),
            ..ok_local.clone()
        })
        .is_err()
    );
    assert!(
        validate_local_args(LocalArgs {
            origin: Some("o".repeat(MAX_ORIGIN_BYTES + 1)),
            ..ok_local
        })
        .is_err()
    );

    // GlobalArgs bounds.
    let ok_global = GlobalArgs {
        category: " idea ".into(),
        title: " Better search ".into(),
        body: "b".repeat(MAX_GLOBAL_BODY_BYTES),
        tags: vec!["search".into()],
        client_version: Some(" 0.1.0 ".into()),
    };
    let checked_g = validate_global_args(ok_global.clone()).unwrap();
    assert_eq!(checked_g.client_version.as_deref(), Some("0.1.0"));
    assert!(
        validate_global_args(GlobalArgs {
            body: "b".repeat(MAX_GLOBAL_BODY_BYTES + 1),
            ..ok_global.clone()
        })
        .is_err()
    );
    assert!(
        validate_global_args(GlobalArgs {
            client_version: Some("   ".into()),
            ..ok_global.clone()
        })
        .is_err()
    );
    assert!(
        validate_global_args(GlobalArgs {
            client_version: Some("v".repeat(MAX_CLIENT_VERSION_BYTES + 1)),
            ..ok_global
        })
        .is_err()
    );
}

#[test]
fn bare_host_validation_and_setting_resolution() {
    assert_eq!(resolve_global_host(None).unwrap(), DEFAULT_GLOBAL_HOST);
    assert_eq!(
        resolve_global_host(Some(&Value::Absent)).unwrap(),
        DEFAULT_GLOBAL_HOST
    );
    assert_eq!(
        resolve_global_host(Some(&Value::Text(String::new()))).unwrap(),
        DEFAULT_GLOBAL_HOST
    );
    assert_eq!(
        resolve_global_host(Some(&Value::Text("  custom-1.feedback.dev  ".into()))).unwrap(),
        "custom-1.feedback.dev"
    );
    assert!(resolve_global_host(Some(&Value::Bool(true))).is_err());
    assert!(resolve_global_host(Some(&Value::Text("   ".into()))).is_err());

    for good in ["oneiron.dev", "a", "sub-1.my-host.example", "127.0.0.1"] {
        assert_eq!(validate_bare_host(good).unwrap(), good, "{good}");
    }
    let too_long = "a".repeat(MAX_HOST_BYTES + 1);
    let label_too_long = format!("{}.dev", "a".repeat(64));
    for bad in [
        "",
        "https://oneiron.dev",
        "http://oneiron.dev",
        "oneiron.dev:443",
        "oneiron.dev/feedback",
        "user@oneiron.dev",
        "oneiron .dev",
        "ONEIRON.DEV",
        ".oneiron.dev",
        "oneiron.dev.",
        "-oneiron.dev",
        "oneiron.dev-",
        "oneiron..dev",
        "a.-b.dev",
        "a.b-.dev",
        "oneiron.dév",
        &too_long,
        &label_too_long,
    ] {
        assert!(
            validate_bare_host(bad).is_err(),
            "expected invalid: {bad:?}"
        );
    }
}

#[test]
fn anonymous_payload_and_request_frame_have_exact_allowed_fields_only() {
    let without_ver = validate_global_args(GlobalArgs {
        category: "bug".into(),
        title: "Title".into(),
        body: "Body".into(),
        tags: vec!["a".into()],
        client_version: None,
    })
    .unwrap();
    let v1: JsonValue = serde_json::from_slice(&build_anonymous_payload(&without_ver)).unwrap();
    let keys1: BTreeSet<&str> = v1.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys1,
        BTreeSet::from(["schema", "category", "title", "body", "tags"])
    );
    assert_eq!(v1["schema"], GLOBAL_SCHEMA);

    let with_ver = validate_global_args(GlobalArgs {
        category: "bug".into(),
        title: "Title".into(),
        body: "Body".into(),
        tags: vec![],
        client_version: Some("1.2.3".into()),
    })
    .unwrap();
    let frame = build_global_request_frame(DEFAULT_GLOBAL_HOST.into(), &with_ver);
    assert_eq!(frame.host, DEFAULT_GLOBAL_HOST);
    assert_eq!(frame.method, "POST");
    assert_eq!(frame.path, GLOBAL_PATH);
    assert!(frame.query.is_empty());
    assert_eq!(frame.login, None);
    assert_eq!(frame.look_up, None);
    assert_eq!(
        frame.headers,
        vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ]
    );
    let v2: JsonValue = serde_json::from_slice(&frame.body).unwrap();
    let keys2: BTreeSet<&str> = v2.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(
        keys2,
        BTreeSet::from([
            "schema",
            "category",
            "title",
            "body",
            "tags",
            "client_version"
        ])
    );
    assert_eq!(v2["client_version"], "1.2.3");
}

#[test]
fn list_limit_and_cursor_round_trip() {
    assert_eq!(clamp_limit(None), DEFAULT_LIST_LIMIT);
    assert_eq!(clamp_limit(Some(0)), MIN_LIST_LIMIT);
    assert_eq!(clamp_limit(Some(25)), 25);
    assert_eq!(clamp_limit(Some(999)), MAX_LIST_LIMIT);

    let id = Id::of(Purpose::new("feedback.test"), &[b"item-1"]);
    let cursor = encode_cursor(Moment(1_700_000_000), id);
    assert_eq!(decode_cursor(&cursor), Some((Moment(1_700_000_000), id)));
    assert_eq!(decode_cursor("bad"), None);
    assert_eq!(decode_cursor("123:zzzz"), None);
}

proptest! {
    #[test]
    fn prop_valid_bare_hosts_pass_and_disallowed_chars_fail(
        labels in prop::collection::vec("[a-z0-9]{1,12}", 1..=4),
        bad_ch in prop::sample::select(vec![':', '/', '@', ' ', 'A', 'Z', '_', '?', '#']),
    ) {
        let valid = labels.join(".");
        prop_assert_eq!(validate_bare_host(&valid), Ok(valid.clone()));
        let bad = format!("{valid}{bad_ch}x");
        prop_assert!(validate_bare_host(&bad).is_err());
    }

    #[test]
    fn prop_cursor_round_trip_and_anonymous_payload_keys_are_closed(
        moment in any::<u64>(),
        seed in any::<[u8; 16]>(),
        category in "[a-z0-9_-]{1,16}",
        title in "[A-Za-z0-9][A-Za-z0-9 _.-]{0,39}",
        body in "[A-Za-z0-9][A-Za-z0-9 _.-]{0,79}",
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        client_version in prop::option::of("[0-9]{1,6}\\.[0-9]{1,6}\\.[0-9]{1,6}"),
    ) {
        let id = Id::of(Purpose::new("feedback.prop"), &[&seed]);
        let cursor = encode_cursor(Moment(moment), id);
        prop_assert_eq!(decode_cursor(&cursor), Some((Moment(moment), id)));

        let checked = validate_global_args(GlobalArgs {
            category,
            title,
            body,
            tags,
            client_version: client_version.clone(),
        })
        .unwrap();
        let json: JsonValue = serde_json::from_slice(&build_anonymous_payload(&checked)).unwrap();
        let keys: BTreeSet<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        let mut expected = BTreeSet::from(["schema", "category", "title", "body", "tags"]);
        if client_version.is_some() {
            expected.insert("client_version");
        }
        prop_assert_eq!(keys, expected);
    }
}
