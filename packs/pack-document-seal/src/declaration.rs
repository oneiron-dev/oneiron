//! The declaration of the pack `seal`: one kind, four verbs of its own, one entry per operation of the port it
//! fills, seven Settings. Data only.
use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, levels, port, verbs, words};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Milliseconds each time stamp service is given (the old fetch policy's `timeout_ms`, `crates/oneiron-seal/src/api.rs`).
pub const TIMESTAMP_WAIT_MS: i64 = 5_000;
/// Seconds a time stamp's or a status answer's time may run ahead (`OCSP_PRODUCED_AT_MAX_SKEW_SECS`,
/// `TS_GEN_TIME_MAX_SKEW_SECS` of the old verifier).
pub const VERIFY_TIME_SKEW_SECS: i64 = 300;
/// The most bytes of an outside answer, by purpose (the old `FetchPolicy::default`, `crates/oneiron-seal/src/api.rs`).
pub const ANSWER_SIZE: [(&str, i64); 4] = [("aia", 1_048_576), ("crl", 8_388_608), ("ocsp", 1_048_576), ("tsa", 1_048_576)];

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[SEAL-G2]: the brief asks `BodyForm::Organ` with a compiled part (a body in two parts, need G72; the
    // organ form is a name and no call, need G32). Neither is built and no organ program exists to pin, so the
    // declaration states what runs today: the compiled part. The organ's build is pinned when G72 lands.
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(kinds::IDENTITY, kinds::IDENTITY, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.ports_filled = vec![port::SEAL];
    d.words = Words { purposes: Vec::new(), receipt_words: Vec::new(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // A filler's entry powers, and nothing else: the pack asks no Grant for itself beyond the port it fills.
    d.grant_asked = GrantAsked { powers: verbs::ENTRIES.into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    // The entries write no row and keep no answer: reads, which go with no ask inside `esign`'s seal work.
    let entry = |name, input, output, operation| VerbDecl::read(name, input, output).filling(port::SEAL, operation);
    vec![
        VerbDecl::read(verbs::VERIFY, form::PDF_ARGS, form::REPORT),
        VerbDecl::read(verbs::INSPECT, form::PDF_ARGS, form::INSPECTED),
        VerbDecl::read(verbs::IDENTITY_READ, form::IDENTITY_READ_ARGS, form::IDENTITIES),
        // Set again is its undo: the earlier identity's public part is the caller's to hand in again.
        VerbDecl::write(verbs::IDENTITY_SET, form::IDENTITY_SET_ARGS, form::IDENTITY_WRITTEN, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::IDENTITY_SET }, &[EFFECT_ROWS]),
        entry(verbs::ENTRY_INSPECT, port::FORM_INSPECT_REQUEST, port::FORM_INSPECTED, port::INSPECT),
        entry(verbs::ENTRY_CLEAN, port::FORM_CLEAN_REQUEST, port::FORM_CLEANED, port::CLEAN),
        entry(verbs::ENTRY_SEAL, port::FORM_SEAL_REQUEST, port::FORM_SEAL_ANSWER, port::SEAL_ITEM),
        entry(verbs::ENTRY_VERIFY, port::FORM_VERIFY_REQUEST, port::FORM_VERIFY_ANSWER, port::VERIFY),
        entry(verbs::ENTRY_RENEW, port::FORM_RENEW_REQUEST, port::FORM_SEAL_ANSWER, port::RENEW),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let none = || Value::List(Vec::new());
    let sizes = Value::Map(ANSWER_SIZE.iter().map(|(purpose, bytes)| (purpose.to_string(), Value::Int(*bytes))).collect::<BTreeMap<_, _>>());
    vec![
        KeyDecl::new(keys::LEVEL, Value::Name(levels::HIGHEST), Value::Name(levels::BASELINE_B), CompareRule::NotComparable),
        KeyDecl::new(keys::TIMESTAMP_SERVICES, none(), none(), CompareRule::NotComparable),
        KeyDecl::new(keys::TIMESTAMP_WAIT, Value::Int(TIMESTAMP_WAIT_MS), Value::Int(TIMESTAMP_WAIT_MS), CompareRule::NotComparable),
        // A secret leaving: a hostile PDF may name any address; only a listed origin is asked.
        KeyDecl::new(keys::REVOCATION_ORIGINS, none(), none(), CompareRule::NotComparable).risky(),
        KeyDecl::new(keys::ANSWER_SIZE, sizes.clone(), sizes, CompareRule::NotComparable),
        // It names the key that seals in the owner's name.
        KeyDecl::new(keys::IDENTITY_DEFAULT, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).risky(),
        KeyDecl::new(keys::VERIFY_TIME_SKEW, Value::Int(VERIFY_TIME_SKEW_SECS), Value::Int(0), CompareRule::SmallerIsStricter),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    // The brief's `seal.read` is the three reads' own powers: the power a caller needs is the verb's name.
    vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::VERIFY, verbs::INSPECT, verbs::IDENTITY_READ] }]
}
