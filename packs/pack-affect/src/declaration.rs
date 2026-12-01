//! The declaration of the affect pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, keys, kinds, tagging, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// A day in milliseconds (the old `DAY_SECS`, one place).
pub const DAY_MS: u64 = 86_400_000;

/// The default window of a state, in days (`// CHOICE[AFFECT-4]`).
pub const STATE_WINDOW_DAYS: i64 = 7;

/// Below this count of outcomes the lookup also offers the general ways (old `coping_lookup.rs`).
pub const COPING_COLD_START: i64 = 3;

/// The confidence a general way is offered with, in thousandths (`COPING_PRIOR_CONFIDENCE`, 0.2, old
/// `memory/coping_lookup.rs` line 24).
pub const COPING_PRIOR_CONFIDENCE: i64 = 200;

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");


/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [effects::VAD_ROWS, effects::RATING_ROWS, effects::COPING_CLAIMS, effects::STATE_CLAIMS]
        .into_iter()
        .map(|name| EffectDecl { name, guarded: false })
        .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        // The entry that hears: on the home machine, at the vault's level, under the pack's own Grant.
        JobDecl::hearing(verbs::MARK).under_power(verbs::MARK),
        // Armed for one claim by the entry that hears; fires once at the claim's place.
        JobDecl::new(verbs::RATE_PAY, When::PerArming).at_its_subject().under_power(verbs::RATE_PAY).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(verbs::STATE_DERIVE, When::Setting(keys::STATE_EVERY)).on_the_home_machine().may_be_taken_again(),
    ];
    // NAMES[tagging]: a new reading of a turn arrives as a change of `tag.observation`.
    // NEED[AFFECT-N1]: a claim approved of ANY kind cannot be heard (`hears` names kinds, not Memory's claim table).
    d.hears = vec![tagging::OBSERVATION];
    d.words.error_words = words::ALL.to_vec();
    d.words.role_presets = vec![RolePreset {
        role: MEMBER,
        powers: [
            verbs::READ,
            verbs::COPING_LOOKUP,
            verbs::STATE_GET,
            verbs::ANNOTATE,
            verbs::ANNOTATE_REMOVE,
            verbs::COPING_RECORD,
            verbs::COPING_UPDATE,
            verbs::COPING_WITHDRAW,
        ]
        .into_iter()
        .collect(),
    }];
    d.grant_asked.powers = [verbs::MARK, verbs::RATE_PAY, verbs::STATE_DERIVE, powers::READ, tagging::READ].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A reading by hand: read by the readers of the turn it is on; goes with an erase of the turn (named source).
    let vad = KindDecl::new(kinds::VAD, kinds::VAD, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // A claim's rating: read by whoever reads the claim AND every evidence turn in its mean; goes with an erase of any.
    let claim_vad = KindDecl::new(kinds::CLAIM_VAD, kinds::CLAIM_VAD, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    // `// CHOICE[AFFECT-processed]`: the processed mark stays here as the brief gives it.
    let processed = KindDecl::new(kinds::PROCESSED, kinds::PROCESSED, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let graph = Indexed { words: false, vector: false, graph: true };
    let mut coping = KindDecl::new(kinds::COPING, TABLE_CLAIM, Shape::Claim);
    coping.indexed = graph.clone();
    let mut state = KindDecl::new(kinds::STATE, TABLE_CLAIM, Shape::Claim);
    state.indexed = graph;
    vec![vad, claim_vad, processed, coping, state]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let entry = |name: Name, input: Name, output: Name, effect: Name| VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(name, input, output, STANDING_GRANT_WORK, Undo::Unstated, &[effect])
    };
    vec![
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_OUTPUT),
        VerbDecl::read(verbs::COPING_LOOKUP, form::LOOKUP_ARGS, form::LOOKUP_OUTPUT),
        VerbDecl::read(verbs::STATE_GET, form::STATE_GET_ARGS, form::STATE_GET_OUTPUT),
        VerbDecl::write(verbs::ANNOTATE, form::ANNOTATE_ARGS, form::ANNOTATE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ANNOTATE_REMOVE }, &[effects::VAD_ROWS]),
        VerbDecl::write(verbs::ANNOTATE_REMOVE, form::REMOVE_ARGS, form::REMOVE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::ANNOTATE }, &[effects::VAD_ROWS]),
        // The entry that hears is the core's alone (the guide, part 3: standing-Grant work, no undo stated).
        entry(verbs::MARK, form::HEARD, form::MARKED, effects::RATING_ROWS),
        // The rating is made again from its sources: no verb takes it back, so no undo is stated; it is not one-way.
        VerbDecl::write(verbs::RATE_PAY, form::RATE_ARGS, form::RATE_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::RATING_ROWS]),
        VerbDecl::write(verbs::PROCESSED_MARK, form::PROCESSED_ARGS, form::PROCESSED_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::RATING_ROWS]),
        VerbDecl::write(verbs::COPING_RECORD, form::COPING_RECORD_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::COPING_WITHDRAW }, &[effects::COPING_CLAIMS]),
        VerbDecl::write(verbs::COPING_UPDATE, form::COPING_UPDATE_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::COPING_WITHDRAW }, &[effects::COPING_CLAIMS]),
        VerbDecl::write(verbs::COPING_WITHDRAW, form::COPING_WITHDRAW_ARGS, form::COPING_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::COPING_CLAIMS]),
        VerbDecl::write(verbs::STATE_DERIVE, form::DERIVE_ARGS, form::DERIVE_OUTPUT, REVERSIBLE_WORK, Undo::Unstated, &[effects::STATE_CLAIMS]),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    // The job reads the values of its one act, at the vault: each key sits at the vault alone.
    let thirds: BTreeMap<String, Value> =
        [("vad", 334), ("goal_velocity", 333), ("engagement", 333)].into_iter().map(|(k, v)| (k.to_string(), Value::Int(v))).collect();
    let weights = KeyDecl::new(keys::STATE_WEIGHTS, Value::Map(thirds.clone()), Value::Map(thirds), CompareRule::NotComparable);
    let nightly = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    let every = KeyDecl::new(keys::STATE_EVERY, nightly.clone(), nightly, CompareRule::NotComparable)
        .on_change(ChangeHook { jobs_armed_again: vec![verbs::STATE_DERIVE], waits_cleared: Vec::new() });
    vec![
        int(keys::STATE_WINDOW, STATE_WINDOW_DAYS).at(&[PlaceKind::Vault]),
        weights.at(&[PlaceKind::Vault]),
        int(keys::COPING_COLD_START, COPING_COLD_START).at(&[PlaceKind::Vault]),
        int(keys::COPING_PRIOR_CONFIDENCE, COPING_PRIOR_CONFIDENCE).at(&[PlaceKind::Vault]),
        every,
    ]
}
