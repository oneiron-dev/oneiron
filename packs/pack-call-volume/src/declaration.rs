//! The declaration of the call-volume pack (the brief, section 2). Data only.

use crate::forms::names as form;
use crate::{EFFECT_QUESTION_ROWS, PACK, keys, kinds, outside, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles::{ADMIN, STEWARD};
use core_pack_api::decls::schedule::{JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// Today's numbers, read from the old code (`wire_health.rs`, `verbs/wire_health.rs`, `wire_health/evidence.rs`).
pub const WINDOW_SECONDS: i64 = 60;
pub const PER_VERB: i64 = 50_000_000;
pub const PER_CALLER: i64 = 1_000_000;
pub const SWEEP_EVERY_MS: u64 = 15_000;
pub const SWEEP_PAGE: i64 = 256;
pub const ANSWER_COVERS_SECONDS: i64 = 3_600;
pub const OUTCOME_HORIZON_SECONDS: i64 = 30 * 86_400;
pub const QUESTION_MAX_NAMES: i64 = 16;

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(kinds::QUESTION, kinds::TABLE_QUESTION, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_QUESTION_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // A missed sweep is not made up: it lapses after one period (the old worker's tick was a plain interval).
    d.jobs = vec![JobDecl::new(verbs::SWEEP, When::Setting(keys::SWEEP_EVERY)).lapse_after(LapseAfter::Fixed { ms: SWEEP_EVERY_MS })];
    d.words = Words {
        purposes: vec![Name::new("volume.verb_subject")],
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself: its own job's acts, and the nested calls of that job.
    // NAMES[tasks]: `tasks.ask` and `tasks.get` by the published names. `checkin.decide` is need G9, not built: not named.
    d.grant_asked = GrantAsked {
        powers: [verbs::REPORT, verbs::SWEEP, verbs::ANSWER, outside::TASKS_ASK, outside::TASKS_GET, core_pack_api::decls::grant::powers::READ]
            .into_iter()
            .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_QUESTION_ROWS];
        vec![
        // A report opens or counts into a question; a label records a later word and takes no row back, so the
        // undo is not stated (the brief named `volume.label`; a label undoes nothing of a report).
        VerbDecl::write(verbs::REPORT, form::REPORT_ARGS, form::REPORTED, classes::REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::write(verbs::SWEEP, form::SWEEP_ARGS, form::SWEPT, classes::REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::write(verbs::ANSWER, form::ANSWER_ARGS, form::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &fx),
        // A label replaces a label.
        VerbDecl::write(verbs::LABEL, form::LABEL_ARGS, form::MOVED, classes::REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::LABEL }, &fx),
        VerbDecl::read(verbs::QUESTIONS, form::QUESTIONS_ARGS, form::QUESTIONS_SEEN),
        VerbDecl::read(verbs::GET, form::QUESTION_REF, form::QUESTION_SEEN),
    ]
}

fn int(name: Name, value: i64) -> KeyDecl {
    KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable)
}

/// Every key at the vault (the job reads them), every one NORMAL (ruling (a)): a threshold guards nothing.
fn declared_keys() -> Vec<KeyDecl> {
    let every = Trigger::Every { period_ms: SWEEP_EVERY_MS, first: None }.to_value();
    vec![
        KeyDecl::new(keys::ON, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable),
        int(keys::WINDOW, WINDOW_SECONDS),
        // G207: a key with a range is not built; a threshold of 0 or below reads as "every report crosses".
        int(keys::PER_VERB, PER_VERB),
        int(keys::PER_CALLER, PER_CALLER),
        KeyDecl::new(keys::SWEEP_EVERY, every.clone(), every, CompareRule::NotComparable),
        int(keys::SWEEP_PAGE, SWEEP_PAGE),
        int(keys::ANSWER_COVERS_SECONDS, ANSWER_COVERS_SECONDS),
        int(keys::OUTCOME_HORIZON_SECONDS, OUTCOME_HORIZON_SECONDS),
        KeyDecl::new(keys::QUESTION_MAX_NAMES, Value::Int(QUESTION_MAX_NAMES), Value::Int(QUESTION_MAX_NAMES), CompareRule::SmallerIsStricter),
    ]
}

/// Admin holds the reads and the label (the Owner holds every power); Steward holds the reads.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::QUESTIONS, verbs::GET];
    vec![
        RolePreset { role: ADMIN, powers: reads.clone().into_iter().chain([verbs::LABEL]).collect() },
        RolePreset { role: STEWARD, powers: reads.to_vec() },
    ]
}
