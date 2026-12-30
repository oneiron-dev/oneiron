//! The declaration of the sandbox pack: data the core carries it by.

use crate::forms::names as form;
use crate::{PACK, PACK_TEXT, keys, labels, values, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{
    BodyForm, Declaration, FencePolicyDecl, FileDecl, RolePreset, VerbDecl, Version, Words,
};

pub const VERSION: Version = Version::new(0, 4, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // No kind: `sandbox.manifest` is written by nobody until the Gate's runner tells this pack of a START (SBX-N1).
    // CHOICE[SBX-1]: no verb starts a guest; the Gate serves the runner port with the host's interpreters (J1).
    d.verbs = vec![VerbDecl::read(verbs::FENCES, form::FENCES_ASKED, form::FENCES_ANSWER)];
    d.keys = declared_keys();
    d.fence_policy = Some(FencePolicyDecl {
        foreign_fence: keys::FOREIGN_FENCE,
        unproven_fence: keys::UNPROVEN_FENCE,
        unproven_fence_payment_keys: keys::UNPROVEN_FENCE_PAYMENT_KEYS,
        network: keys::NETWORK,
        label_fence_unproven: labels::FENCE_UNPROVEN,
        label_foreign_code_reaches_the_engine: labels::FOREIGN_CODE_REACHES_THE_ENGINE,
    });
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: Vec::new(),
        error_words: words::ERROR_ALL.to_vec(),
        role_presets: vec![RolePreset { role: MEMBER, powers: [verbs::FENCES].into_iter().collect() }],
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn name(value: &str) -> Value {
    Value::Name(Name::parse(value).expect("a value of this pack's keys is a name"))
}

/// The three risky fence keys of ruling (a) and the two risky workspace overrides.
fn declared_keys() -> Vec<KeyDecl> {
    vec![
        KeyDecl::new(keys::FOREIGN_FENCE, name(values::MICROVM_ELSE_CONTAINER), name(values::MICROVM), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Machine])
            .risky(),
        KeyDecl::new(keys::NETWORK, name(values::RELAY), name(values::NONE), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
        KeyDecl::new(keys::UNPROVEN_FENCE_PAYMENT_KEYS, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter)
            .at(&[PlaceKind::Vault, PlaceKind::Machine])
            .risky(),
        KeyDecl::new(keys::UNPROVEN_FENCE, name(values::RUN_LABELLED), name(values::REFUSE), CompareRule::NotComparable)
            .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
            Value::Bool(false),
            Value::Bool(true),
            CompareRule::TrueIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::WORKSPACE_PLACEMENT,
            name(values::SPLIT_BUILD_VOLUME),
            name(values::SPLIT_BUILD_VOLUME),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::WORKSPACE_LAY_MODE,
            name(values::REFLINK_ELSE_DELTA),
            name(values::REFLINK_ELSE_DELTA),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::WORKSPACE_HEADROOM_MIN_BYTES,
            Value::Int(1_073_741_824),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::WORKSPACE_RESCUE_RESERVE_BYTES,
            Value::Int(268_435_456),
            Value::Int(i64::MAX),
            CompareRule::LargerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine]),
        KeyDecl::new(
            keys::WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine])
        .risky(),
        KeyDecl::new(
            keys::WORKSPACE_EVICT_ON_FAILED_RESCUE,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Machine])
        .risky(),
    ]
}
