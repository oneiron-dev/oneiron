//! The declaration of the train pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, effects, gpu, keys, kinds, ports, skills, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::grant::owner_open_key;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach,
    RolePreset, Undo, VerbDecl, Version, Words,
};

pub const VERSION: Version = Version::new(0, 3, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The skill the pack ships, `train-decision`: its text, and the program beside it. Saved with `skills.save`, or
/// forked there with a changed program, it is a recipe a start names by its version.
pub const DECISION_SKILL: &str = include_str!("../skills/train-decision/SKILL.md");
pub const DECISION_PROGRAM: &str = include_str!("../skills/train-decision/scripts/train.py");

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
    d.effects = vec![
        EffectDecl {
            name: effects::SET_SENT,
            guarded: false,
        },
        EffectDecl {
            name: effects::RUN_ROWS,
            guarded: false,
        },
    ];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // NOT YET: the entry that hears `gpu.order_state` (the order's end wakes the take). An install refuses a heard
    // kind that nobody in the build declares, and `gpu-jobs` has not landed: `train.take` is called by hand until then.
    d.ports_offered = vec![compute_port()];
    d.words = Words {
        purposes: [
            crate::pure::PURPOSE_SIDE,
            crate::pure::PURPOSE_CHECKPOINT,
            crate::pure::PURPOSE_SPEC,
            crate::pure::PURPOSE_RUN,
            crate::pure::PURPOSE_SOURCE,
        ]
        .iter()
        .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
        .collect(),
        receipt_words: words::RECEIPT_WORDS.to_vec(),
        error_words: words::ERROR_WORDS.to_vec(),
        role_presets: role_presets(),
    };
    use core_pack_api::decls::grant::powers::{DELETE, READ};
    // The Grant it asks for itself: the entry that hears, the take and the test it runs, the order verbs of
    // `gpu-jobs` those reach, Memory's read, and Memory's delete (a discard deletes the set's records by it, and the
    // pack is on the way of that nested act). The set of `model.roles` and `judge.head` is NOT here: a bind's
    // nested set runs under the caller's own power (an Owner's, or a Grant of his that names it).
    // `gpu.order.by_key` (gpu-jobs' twelfth issue): a cancel's and a give-up's read of a run still dispatching, by
    // the run's key; it places nothing. `skills.get`: a start reads the versions it names. The two reads of a
    // ticket's order and the withdraw: a run whose order a ticket places is followed, and ended, by them.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::TAKE,
            verbs::TEST,
            verbs::PIN_DISPATCH,
            verbs::MARK_DISCARDING,
            gpu::ORDER_PLACE,
            gpu::ORDER_CANCEL,
            gpu::ORDER_READ,
            gpu::OUTPUT_READ,
            gpu::WORKLOAD_PIN,
            READ,
            DELETE,
            gpu::ORDER_BY_KEY,
            gpu::ORDER_LIST,
            gpu::ORDER_FOR_TICKET,
            gpu::ORDER_BOUND,
            gpu::WORKLOAD_WITHDRAW,
            skills::GET,
        ]
        .into_iter()
        .collect(),
    };
    let shipped = |path: &str, text: &str| FileDecl::of(path, text.as_bytes());
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        shipped("skills/train-decision/SKILL.md", DECISION_SKILL),
        shipped("skills/train-decision/scripts/train.py", DECISION_PROGRAM),
    ];
    d
}

/// Why a part of a set stays on the machine that cut it.
pub const SET_STAYS: &str =
    "a part of a set holds people's words cut for one training on this machine";

/// The kinds. A set part is a record of Memory's made from the rows it was cut from: an erase of one of them takes
/// the part and its large bytes. A result (one row per returned file, with its large bytes) and a score hold no word
/// of a person: they are rows beside the run in the pack's own table (`<run>/result/<file>`, `<run>/score`), and go
/// with the run's row. Under the owner's ruling (TRAIN-Q1, 30 Nov) a model is not deleted for an erased row, so no
/// erase of a source reaches them.
fn declared_kinds() -> Vec<KindDecl> {
    // A part holds people's words cut for one training: the brief (section 2) does not say that it travels, so it
    // stays on the machine that cut it, its large bytes with it.
    let set = KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::SET, TABLE_RECORD, Shape::Record)
    }
    .stays_on_one_machine(SET_STAYS);
    let run = KindDecl {
        erased_with: vec![kinds::RESULT, kinds::SCORE],
        ..KindDecl::new(kinds::RUN, kinds::TABLE_RUN, Shape::Table)
    };
    let base = |name: Name| KindDecl::new(name, kinds::TABLE_BASE, Shape::Table);
    vec![
        run,
        set,
        KindDecl::new(kinds::RESULT, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::SCORE, kinds::TABLE_RUN, Shape::Table),
        base(kinds::BASE),
        base(kinds::BASE_FILE),
    ]
}

/// The port an outside service trains through. A connector pack fills it; its own port leaves the vault.
fn compute_port() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| {
        PortOperation::new(name, Reach::Inside, request, answer)
    };
    PortDecl::new(ports::COMPUTE, form::COMPUTE_ASK, form::COMPUTE_STATE)
        .with(op(
            ports::COMPUTE_TRAIN,
            form::COMPUTE_ASK,
            form::COMPUTE_STATE,
        ))
        .with(op(
            ports::COMPUTE_POLL,
            form::COMPUTE_KEY,
            form::COMPUTE_STATE,
        ))
        .with(op(
            ports::COMPUTE_FETCH,
            form::COMPUTE_FETCH,
            form::COMPUTE_BYTES,
        ))
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [effects::RUN_ROWS];
    let work = |name: Name, input: Name, undo: Undo| {
        VerbDecl::write(name, input, form::RUN_OUTCOME, REVERSIBLE_WORK, undo, &rows)
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    // One-way: the port `train.compute` has no stop, so `train.cancel` cannot tell the service, and a run sent out
    // goes on (and is billed) until the service ends it. The money is the nested paying verb's (the connector's),
    // which holds on the payer's line: this verb declares no loss of its own.
    let outside = VerbDecl::write(
        verbs::START_OUTSIDE,
        form::START_OUTSIDE_ARGS,
        form::RUN_OUTCOME,
        OUTBOUND_SEND,
        Undo::OneWay,
        &[effects::SET_SENT, effects::RUN_ROWS],
    )
    .calling(ports::COMPUTE, ports::COMPUTE_TRAIN)
    .calling(ports::COMPUTE, ports::COMPUTE_POLL);
    vec![
        VerbDecl::read(verbs::READ, form::RUN_REF, form::RUN_SEEN),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::RUNS),
        VerbDecl::write(
            verbs::PREPARE,
            form::PREPARE_ARGS,
            form::PREPARED,
            REVERSIBLE_WORK,
            by(verbs::DISCARD),
            &rows,
        ),
        work(verbs::START, form::START_ARGS, by(verbs::CANCEL)),
        outside,
        work(verbs::TAKE, form::RUN_REF, Undo::OneWay)
            .calling(ports::COMPUTE, ports::COMPUTE_POLL)
            .calling(ports::COMPUTE, ports::COMPUTE_FETCH),
        work(verbs::TEST, form::RUN_REF, Undo::OneWay),
        // Not built: both refuse every call, so neither promises the other as its undo until they are.
        work(verbs::BIND, form::BIND_ARGS, Undo::Unstated),
        work(verbs::UNBIND, form::RUN_REF, Undo::Unstated),
        // A cancel ends an order that cannot be placed again under the same act: it is one-way.
        work(verbs::CANCEL, form::RUN_REF, Undo::OneWay),
        // A start's binding (filler or order, spec, key), committed before the dispatch: never chosen again.
        work(verbs::PIN_DISPATCH, form::PIN_DISPATCH_ARGS, Undo::OneWay),
        give_up(),
        // A base is kept as an Owner keeps a file: a later keep of the same pin writes the same rows.
        VerbDecl::write(
            verbs::BASE_KEEP_FILE,
            form::BASE_FILE_IN,
            form::FILE_PIN,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &rows,
        ),
        VerbDecl::write(
            verbs::BASE_KEEP,
            form::BASE_MANIFEST,
            form::CHECKPOINT_PIN,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &rows,
        ),
        // A discard's first commit: from it, only a discard goes on, until every part is gone.
        work(verbs::MARK_DISCARDING, form::RUN_REF, Undo::OneWay),
        // A discard removes the set's records: what was cut is cut again by a new prepare, not restored.
        work(verbs::DISCARD, form::RUN_REF, Undo::OneWay),
    ]
}

/// `train.give_up`: in no preset. A run dispatching here is given up by its starter at the run's own place, or by
/// the Owner, who finds its order by gpu-jobs' list and read. One-way, and it names its loss: the copy at the service
/// (the training part sent, the result it may hold), or an order that may stand at gpu-jobs when gpu-jobs could not
/// answer the Owner, is left there, and the run's own record of it goes.
fn give_up() -> VerbDecl {
    let mut verb = VerbDecl::write(
        verbs::GIVE_UP,
        form::RUN_REF,
        form::RUN_OUTCOME,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[effects::RUN_ROWS],
    );
    verb.losses = vec![Loss::DataWithNoCopy];
    verb
}

/// The Setting keys, each with today's value and one mark.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let int = |name: Name, value: i64| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(value),
            CompareRule::NotComparable,
        )
    };
    let name = |key: Name, value: &str| {
        let v = Value::Name(Name::parse(value).expect("a default word is a name"));
        KeyDecl::new(key, v.clone(), v, CompareRule::NotComparable)
    };
    let mut keys = vec![
        name(keys::NOT_WORSE_MARGIN, "noise"),
        name(keys::PROBE_TOLERANCE, "recipe"),
        int(keys::TRIAL_READ_BUDGET_SECS, TRIAL_READ_BUDGET_SECS),
        int(
            keys::DRAFTER_FOLLOWED_DIVERGENCES_MAX,
            DRAFTER_FOLLOWED_DIVERGENCES_MAX,
        ),
        int(
            keys::DRAFTER_READY_DEADLINE_SECS,
            DRAFTER_READY_DEADLINE_SECS,
        ),
        KeyDecl::new(
            keys::DATA_RIGHTS_CONFIRMED,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
    ];
    let openings = [
        verbs::READ,
        verbs::LIST,
        verbs::START,
        verbs::START_OUTSIDE,
        verbs::CANCEL,
        verbs::TAKE,
        verbs::GIVE_UP,
        verbs::DISCARD,
    ];
    keys.extend(openings.map(|verb| {
        let key = owner_open_key(verb.as_str()).expect("a training verb has an opening key");
        KeyDecl::new(
            key,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky()
    }));
    keys
}

/// A member reads the runs they started (the body shows a run to its starter and to an Owner); every other verb is
/// in no preset (an Owner holds every power).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::MEMBER;
    vec![RolePreset {
        role: MEMBER,
        powers: vec![verbs::READ, verbs::LIST],
    }]
}
