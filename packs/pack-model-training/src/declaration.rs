//! The declaration of the train pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, gpu, keys, kinds, ports, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The entry that hears an order of `gpu-jobs` change state: it takes a returned run and scores a taken one.
pub const HEARD_ORDER: Name = Name::new("train.heard_order");

/// Today's values of the numbers the old code held as constants.
pub mod defaults {
    /// Old `crates/oneiron-server/src/ai_host/training_pack/question_trial.rs`, `READ_BUDGET`.
    pub const TRIAL_READ_BUDGET_SECS: i64 = 120;
    /// Old `crates/oneiron-server/src/models/drafter_evaluator.rs`, `MAX_FOLLOWED_DIVERGENCES`.
    pub const DRAFTER_FOLLOWED_DIVERGENCES_MAX: i64 = 8;
    /// Old `drafter_evaluator.rs`: the three 30 minute waits, one Setting.
    pub const DRAFTER_READY_DEADLINE_SECS: i64 = 1_800;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: effects::SET_SENT, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The order's end wakes the take, and a taken run's scoring order wakes the score: one entry that hears.
    d.hears = vec![gpu::ORDER_STATE];
    d.jobs = vec![JobDecl::hearing(HEARD_ORDER).under_power(HEARD_ORDER)];
    d.ports_offered = vec![compute_port()];
    d.words = Words {
        purposes: [crate::pure::PURPOSE_SIDE, crate::pure::PURPOSE_CHECKPOINT, crate::pure::PURPOSE_SPEC, crate::pure::PURPOSE_RUN]
            .iter()
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    use core_pack_api::decls::grant::powers::READ;
    // The Grant it asks for itself: the entry that hears, the take and the test it runs, the order verbs of
    // `gpu-jobs` those reach, and Memory's read. The set of `model.roles` and `judge.head` is NOT here: a bind's
    // nested set runs under the caller's own power (an Owner's, or a Grant of his that names it).
    d.grant_asked = GrantAsked {
        powers: [HEARD_ORDER, verbs::TAKE, verbs::TEST, gpu::ORDER_PLACE, gpu::ORDER_READ, gpu::OUTPUT_READ, gpu::WORKLOAD_PIN, READ].into_iter().collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. A set part is a record of Memory's made from the rows it was cut from: an erase of one of them takes
/// the part and its large bytes. A result (one row per returned file, with its large bytes) and a score hold no word
/// of a person: they are rows beside the run in the pack's own table (`<run>/result/<file>`, `<run>/score`), and go
/// with the run's row. Under the owner's ruling (TRAIN-Q1, 30 Nov) a model is not deleted for an erased row, so no
/// erase of a source reaches them.
fn declared_kinds() -> Vec<KindDecl> {
    let set = KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(kinds::SET, TABLE_RECORD, Shape::Record) };
    let run = KindDecl { erased_with: vec![kinds::RESULT, kinds::SCORE], ..KindDecl::new(kinds::RUN, kinds::TABLE_RUN, Shape::Table) };
    vec![run, set, KindDecl::new(kinds::RESULT, kinds::TABLE_RUN, Shape::Table), KindDecl::new(kinds::SCORE, kinds::TABLE_RUN, Shape::Table)]
}

/// The port an outside service trains through. A connector pack fills it; its own port leaves the vault.
fn compute_port() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(ports::COMPUTE, form::COMPUTE_ASK, form::COMPUTE_STATE)
        .with(op(ports::COMPUTE_TRAIN, form::COMPUTE_ASK, form::COMPUTE_STATE))
        .with(op(ports::COMPUTE_POLL, form::COMPUTE_KEY, form::COMPUTE_STATE))
        .with(op(ports::COMPUTE_FETCH, form::COMPUTE_FETCH, form::COMPUTE_BYTES))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let work = |name: Name, input: Name, undo: Undo| VerbDecl::write(name, input, form::RUN_OUTCOME, REVERSIBLE_WORK, undo, &[]);
    let by = |verb: Name| Undo::ByVerb { verb };
    let mut outside = VerbDecl::write(verbs::START_OUTSIDE, form::START_OUTSIDE_ARGS, form::RUN_OUTCOME, OUTBOUND_SEND, by(verbs::CANCEL), &[effects::SET_SENT])
        .calling(ports::COMPUTE, ports::COMPUTE_TRAIN);
    outside.losses = vec![Loss::MoneyLeaving];
    vec![
        VerbDecl::read(verbs::READ, form::RUN_REF, form::RUN_SEEN),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::RUNS),
        VerbDecl::write(verbs::PREPARE, form::PREPARE_ARGS, form::PREPARED, REVERSIBLE_WORK, by(verbs::DISCARD), &[]),
        work(verbs::START, form::START_ARGS, by(verbs::CANCEL)),
        outside,
        work(verbs::TAKE, form::RUN_REF, Undo::OneWay).calling(ports::COMPUTE, ports::COMPUTE_POLL).calling(ports::COMPUTE, ports::COMPUTE_FETCH),
        work(verbs::TEST, form::RUN_REF, Undo::OneWay),
        work(verbs::BIND, form::BIND_ARGS, by(verbs::UNBIND)),
        work(verbs::UNBIND, form::RUN_REF, by(verbs::BIND)),
        // A cancel ends an order that cannot be placed again under the same act: it is one-way.
        work(verbs::CANCEL, form::RUN_REF, Undo::OneWay),
        // A discard removes the set's records: what was cut is cut again by a new prepare, not restored.
        work(verbs::DISCARD, form::RUN_REF, Undo::OneWay),
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(HEARD_ORDER, form::NOTHING, form::NOTHING, STANDING_GRANT_WORK, Undo::Unstated, &[]) }
            .calling(ports::COMPUTE, ports::COMPUTE_POLL)
            .calling(ports::COMPUTE, ports::COMPUTE_FETCH),
    ]
}

/// The Setting keys, each with today's value and one mark.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    let name = |key: Name, value: &str| {
        let v = Value::Name(Name::parse(value).expect("a default word is a name"));
        KeyDecl::new(key, v.clone(), v, CompareRule::NotComparable)
    };
    let empty = Value::Map(BTreeMap::new());
    vec![
        // Which sources that hold other people may enter a model's weights: the Owner's choice, off for each.
        // RISKY: their rows in weights cannot be taken back short of dropping the model.
        KeyDecl::new(keys::SOURCES_OTHERS, empty.clone(), empty, CompareRule::SubsetIsStricter).risky(),
        name(keys::NOT_WORSE_MARGIN, "noise"),
        name(keys::PROBE_TOLERANCE, "recipe"),
        int(keys::TRIAL_READ_BUDGET_SECS, TRIAL_READ_BUDGET_SECS),
        int(keys::DRAFTER_FOLLOWED_DIVERGENCES_MAX, DRAFTER_FOLLOWED_DIVERGENCES_MAX),
        int(keys::DRAFTER_READY_DEADLINE_SECS, DRAFTER_READY_DEADLINE_SECS),
        KeyDecl::new(keys::DATA_RIGHTS_CONFIRMED, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).risky(),
    ]
}

/// A member reads the runs they started; every other verb is in no preset (an Owner holds every power).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    vec![RolePreset { role: MEMBER, powers: vec![verbs::READ, verbs::LIST] }]
}
