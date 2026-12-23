//! The declaration of the call-volume pack (the brief, section 2). Data only.

use crate::forms::names as form;
use crate::{EFFECT_QUESTION_ROWS, PACK, keys, kinds, outside, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::{ADMIN, STEWARD};
use core_pack_api::decls::schedule::{JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 3, 0);

/// Today's numbers, read from the old code (`wire_health.rs`, `verbs/wire_health.rs`, `wire_health/evidence.rs`).
pub const WINDOW_SECONDS: i64 = 60;
pub const PER_VERB: i64 = 50_000_000;
pub const PER_CALLER: i64 = 1_000_000;
pub const SWEEP_EVERY_MS: u64 = 15_000;
pub const SWEEP_PAGE: i64 = 256;
pub const ANSWER_COVERS_SECONDS: i64 = 3_600;

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        // A caller's question is keyed by the caller's id: it goes with the erase of that person or agent.
        KindDecl::new(kinds::QUESTION, kinds::TABLE_QUESTION, Shape::Table)
            .goes_with(&[kinds::PERSON])
            .both_stand(),
        KindDecl::new(kinds::SWEEP_PLACE, kinds::TABLE_SWEEP_PLACE, Shape::Table),
    ];
    d.effects = vec![EffectDecl { name: EFFECT_QUESTION_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // A missed sweep is not made up: it lapses after one period (the old worker's tick was a plain interval).
    // The one job that hears: the erase of a person or an agent takes its id out of the questions that name it.
    // The settlement of `tasks` is heard too: a body is given another pack's row only of a kind it hears (the
    // core's view, need C-2), and the sweep reads the settlement of its ask. Its entry does nothing with it.
    d.hears = vec![kinds::PERSON, outside::TASKS_SETTLEMENT];
    d.jobs = vec![
        JobDecl::new(verbs::SWEEP, When::Setting(keys::SWEEP_EVERY)).lapse_after(LapseAfter::Fixed { ms: SWEEP_EVERY_MS }),
        JobDecl::hearing(verbs::HEARD).under_power(powers::WORK),
    ];
    d.words = Words {
        purposes: vec![Name::new("volume.verb_subject"), Name::new("volume.sweep_order")],
        receipt_words: Vec::new(),
        error_words: words::ERRORS.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself, only what its code uses: its job's act, that act's nested call, the read of
    // the settlement row of `tasks` the sweep looks at, the work of its entry that hears and that entry's nested
    // withdrawal of an ask. NAMES[tasks]: `tasks.ask`, `tasks.ask.withdraw`.
    // CHOICE[vol-2]: the count is the core's (two tallies, need G189) and is never kept by this pack; until G189 a
    // host reports, so the pack asks no power to report for itself.
    d.grant_asked = GrantAsked { powers: [verbs::SWEEP, outside::TASKS_ASK, outside::TASKS_ASK_WITHDRAW, outside::TASKS_GET, powers::READ, powers::WORK].into_iter().collect() };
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
        // The entry that hears: only the core calls it, with the changes it made the frame of.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::HEARD, form::HEARD, form::SCRUBBED, classes::STANDING_GRANT_WORK, Undo::Unstated, &fx) },
        // A label replaces a label and cannot be taken back to none: no undo is stated.
        VerbDecl::write(verbs::LABEL, form::LABEL_ARGS, form::MOVED, classes::REVERSIBLE_WORK, Undo::Unstated, &fx),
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
        // G207: a key with a range is not built; the body reads a threshold of 0 or below as the default.
        int(keys::PER_VERB, PER_VERB),
        int(keys::PER_CALLER, PER_CALLER),
        KeyDecl::new(keys::SWEEP_EVERY, every.clone(), every, CompareRule::NotComparable),
        int(keys::SWEEP_PAGE, SWEEP_PAGE),
        int(keys::ANSWER_COVERS_SECONDS, ANSWER_COVERS_SECONDS),
        // Not set: a label may be written at any time, and a question keeps every name.
        not_set(keys::OUTCOME_HORIZON_SECONDS),
        not_set(keys::QUESTION_MAX_NAMES),
    ]
}

/// A limit nobody set: `Absent`, the loosest. A smaller number is stricter, and 0 the strictest.
fn not_set(name: Name) -> KeyDecl {
    KeyDecl::new(
        name,
        Value::Absent,
        Value::Int(0),
        CompareRule::SmallerIsStricter,
    )
    .absent(AbsentEnd::Loosest, ValueType::Int)
}

/// Admin holds the reads and the label (the Owner holds every power); Steward holds the reads.
fn role_presets() -> Vec<RolePreset> {
    let reads = [verbs::QUESTIONS, verbs::GET];
    vec![
        RolePreset { role: ADMIN, powers: reads.clone().into_iter().chain([verbs::LABEL]).collect() },
        RolePreset { role: STEWARD, powers: reads.to_vec() },
    ]
}
