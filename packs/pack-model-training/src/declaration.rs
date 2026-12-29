//! The declaration of the train pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{
    PACK, assessment, buildcache, effects, gpu, keys, kinds, models, ports, skills, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Loss, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl,
    PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words, act_power_name,
};

pub const VERSION: Version = Version::new(0, 15, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The skill the pack ships, `train-decision`: its text, and the program beside it. Saved with `skills.save`, or
/// forked there with a changed program, it is a recipe a start names by its version.
pub const DECISION_SKILL: &str = include_str!("../skills/train-decision/SKILL.md");
pub const DECISION_PROGRAM: &str = include_str!("../skills/train-decision/scripts/train.py");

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
    d.act_powers = vec![
        ActPowerDecl::open(verbs::READ),
        ActPowerDecl::open(verbs::LIST),
        ActPowerDecl::open(verbs::START),
        ActPowerDecl::open(verbs::CANCEL),
        ActPowerDecl::open(verbs::TAKE),
        ActPowerDecl::shut(verbs::START_OUTSIDE, Loss::SecretLeaving),
        ActPowerDecl::shut(verbs::GIVE_UP, Loss::DataWithNoCopy),
        ActPowerDecl::shut(verbs::DISCARD, Loss::DataWithNoCopy),
    ];
    // A scored result is listed in the catalogue by an act of the pack's own, so that whoever may bind it needs no
    // power over the catalogue.
    d.hears = vec![kinds::SCORE];
    d.jobs = vec![JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD)];
    // NOT YET: hearing `gpu.order_state` too (the order's end wakes the take). An install refuses a heard kind that
    // nobody in the build declares, and `gpu-jobs` has not landed: `train.take` is called by hand until then.
    d.ports_offered = vec![compute_port(), evaluator_port(), cards_port()];
    d.words = Words {
        purposes: [
            crate::pure::PURPOSE_SIDE,
            crate::pure::PURPOSE_CHECKPOINT,
            crate::pure::PURPOSE_SPEC,
            crate::pure::PURPOSE_RUN,
            crate::pure::PURPOSE_SOURCE,
            crate::pure::PURPOSE_EVALUATION,
            assessment::PURPOSE_TEST,
            assessment::PURPOSE_PLAN,
            assessment::PURPOSE_OCCURRENCE,
            assessment::PURPOSE_OUTPUT,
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
    // pack is on the way of that nested act). `train.bind` is NOT here: no act of the pack's own binds a result. A
    // bind and an unbind pass through the pack to the core's change of one seat and to the read of the route it gives,
    // so those two powers stand here beside `train.unbind`, under which a bind pins its way back; the caller is asked
    // for each of them too, and the caller's own key signs the change. The two puts of the catalogue are for the entry
    // that hears.
    // `gpu.order.by_key` (gpu-jobs' twelfth issue): a cancel's and a give-up's read of a run still dispatching, by
    // the run's key; it places nothing. `skills.get`: a start reads the versions it names. The two reads of a
    // ticket's order and the withdraw: a run whose order a ticket places is followed, and ended, by them.
    // `gpu.order.place_open`: a run whose files must first be fetched opens a network, and its order is placed by the
    // rule that asks the Owner first. The three verbs of the build cache: a start keys and looks up its build steps,
    // `train.inputs` reads a served step's outputs, and a take stores what a step that succeeded made. Each is a verb a
    // program may call itself; `gpu.order.authorize`, a person's own act, is not here.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::TAKE,
            verbs::TEST,
            verbs::PIN_TEST,
            verbs::PIN_DISPATCH,
            verbs::MARK_DISCARDING,
            gpu::ORDER_PLACE,
            gpu::ORDER_PLACE_OPEN,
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
            buildcache::KEY,
            buildcache::LOOKUP,
            buildcache::STORE,
            verbs::HEARD,
            models::MODEL_PUT,
            models::OFFER_PUT,
            verbs::UNBIND,
            SET_SEAT,
            models::OFFERS,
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

/// The core's power to change a Setting, which its change of one seat asks (`setting.seat_slot`).
const SET_SEAT: Name = Name::new("setting.set");

/// Why a part of a set stays on the machine that cut it.
pub const SET_STAYS: &str =
    "a part of a set holds people's words cut for one training on this machine";
/// Why what a version of a test wrote stays there with it.
pub const TEST_OUTPUT_STAYS: &str =
    "what a version answered on a held-out case stays with the set the case was cut for";

/// The kinds. A set part is a record of Memory's made from the rows it was cut from: an erase of one of them takes
/// the part and its large bytes. A result (one row per returned file, with its large bytes) and a score hold no word
/// of a person: they are rows beside the run in the pack's own table (`<run>/result/<file>`, `<run>/score`), and go
/// with the run's row. Under the owner's ruling (TRAIN-Q1, 30 Nov) a model is not deleted for an erased row, so no
/// erase of a source reaches them. A test's row (`<run>/test/<comparison>`) is such a row too, and so is the one that
/// says how the seat goes back (`<run>/binding`), and so is what a start pinned on the machine's own disk beside its plan
/// (`<run>/on_disk`: folders, file names, lengths, hashes and a public place, each of the shape of a pin), and so are the
/// build steps it pinned and what became of them (`<run>/build`: commands, names, keys, ids and exits, each a word). What a
/// version answered in a test may say again what its case or its training said: it is a record made from them, and an
/// erase takes it.
fn declared_kinds() -> Vec<KindDecl> {
    // A part holds people's words cut for one training: the brief (section 2) does not say that it travels, so it
    // stays on the machine that cut it, its large bytes with it.
    let set = KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::SET, TABLE_RECORD, Shape::Record)
    }
    .stays_on_one_machine(SET_STAYS);
    let output = KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::TEST_OUTPUT, TABLE_RECORD, Shape::Record)
    }
    .stays_on_one_machine(TEST_OUTPUT_STAYS);
    let run = KindDecl {
        erased_with: vec![
            kinds::RESULT,
            kinds::SCORE,
            kinds::TEST,
            kinds::BINDING,
            kinds::ON_DISK,
            kinds::JUDGING,
            kinds::RECORDS,
            kinds::EVALUATION,
            kinds::BUILD,
        ],
        ..KindDecl::new(kinds::RUN, kinds::TABLE_RUN, Shape::Table)
    };
    let base = |name: Name| KindDecl::new(name, kinds::TABLE_BASE, Shape::Table);
    vec![
        run,
        set,
        output,
        KindDecl::new(kinds::RESULT, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::SCORE, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::TEST, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::BINDING, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::ON_DISK, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::JUDGING, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::RECORDS, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::EVALUATION, kinds::TABLE_RUN, Shape::Table),
        KindDecl::new(kinds::BUILD, kinds::TABLE_RUN, Shape::Table),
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

/// The port the host fills with its supervised evaluator: a pack starts no worker and holds no pin of its runtime.
fn evaluator_port() -> PortDecl {
    let (ask, heard) = (form::EVALUATOR_ASK, form::EVALUATOR_HEARD);
    let run = PortOperation::new(
        ports::EVALUATOR_RUN,
        Reach::Inside,
        ask.clone(),
        heard.clone(),
    );
    PortDecl::new(ports::EVALUATOR, ask, heard).with(run.host_filled())
}

/// The machine's word on whether a run's attempts held their cards alone: filled by the host that runs them.
fn cards_port() -> PortDecl {
    let (ask, seen) = (form::CARDS_ASK, form::CARDS_SEEN);
    let alone = PortOperation::new(ports::CARDS_ALONE, Reach::Inside, ask.clone(), seen.clone());
    PortDecl::new(ports::CARDS, ask, seen).with(alone.host_filled())
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [effects::RUN_ROWS];
    let work = |name: Name, input: Name, undo: Undo| {
        VerbDecl::write(name, input, form::RUN_OUTCOME, REVERSIBLE_WORK, undo, &rows)
    };
    let by = |verb: Name| Undo::ByVerb { verb };
    let seat = |name: Name, input: Name, undo: Name| {
        let undo = by(undo);
        VerbDecl::write(
            name,
            input,
            form::SEAT_OUTCOME,
            REVERSIBLE_WORK,
            undo,
            &rows,
        )
    };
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
        VerbDecl::read(verbs::INPUTS, form::INPUTS_ASK, form::INPUTS_SEEN),
        VerbDecl::read(verbs::RESULT_FILE, form::RESULT_ASK, form::RESULT_SEEN),
        VerbDecl::read(verbs::RECORDS, form::RUN_REF, form::RUN_JUDGED),
        VerbDecl::read(verbs::JUDGE, form::JUDGE_ARGS, form::JUDGE_SEEN),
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
            .calling(ports::COMPUTE, ports::COMPUTE_FETCH)
            .calling(ports::CARDS, ports::CARDS_ALONE),
        // The evaluation's order, placed (or followed from its ticket) once: it cannot be placed again under the act.
        VerbDecl::write(
            verbs::EVALUATE,
            form::EVALUATE_ARGS,
            form::EVALUATION_OUTCOME,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &rows,
        ),
        work(verbs::TEST, form::TEST_ARGS, Undo::OneWay)
            .calling(ports::EVALUATOR, ports::EVALUATOR_RUN),
        // What a test is made of, committed before anything is scored: a later look cannot choose it again.
        work(verbs::PIN_TEST, form::PIN_TEST_ARGS, Undo::OneWay),
        seat(verbs::BIND, form::BIND_ARGS, verbs::UNBIND),
        seat(verbs::UNBIND, form::RUN_REF, verbs::BIND),
        // A bind commits its own way back before it changes the seat, so it asks the power to go back.
        VerbDecl {
            power: verbs::UNBIND,
            ..work(verbs::PIN_SEAT, form::PIN_SEAT_ARGS, by(verbs::UNBIND))
        },
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                verbs::HEARD,
                form::HEARD,
                form::NOTHING,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &rows,
            )
        },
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

/// The Setting keys, each with its default and one mark.
fn declared_keys() -> Vec<KeyDecl> {
    // A cap or a deadline nobody set is none: nothing that still works is ended for a number no person gave.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let name = |key: Name, value: &str| {
        let v = Value::Name(Name::parse(value).expect("a default word is a name"));
        KeyDecl::new(key, v.clone(), v, CompareRule::NotComparable)
    };
    let keys = vec![
        name(keys::NOT_WORSE_MARGIN, "noise"),
        // Good defaults B22 (28 Dec 2026): 50 thousandths. `recipe` (still settable) meant a tolerance of 0, so every
        // GGUF export failed its probe against the checkpoint it was made from.
        name(keys::PROBE_TOLERANCE, keys::PROBE_TOLERANCE_DEFAULT),
        not_set(keys::TRIAL_READ_BUDGET_SECS),
        not_set(keys::DRAFTER_FOLLOWED_DIVERGENCES_MAX),
        not_set(keys::DRAFTER_READY_DEADLINE_SECS),
        not_set(keys::RECORD_NAMES_MAX),
        KeyDecl::new(
            keys::DATA_RIGHTS_CONFIRMED,
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .risky(),
    ];
    keys
}

/// A member reads the runs they started (the body shows a run to its starter and to an Owner); every other verb is
/// in no preset (an Owner holds every power), `train.inputs` too: it hands out the bytes themselves.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER};
    vec![
        RolePreset {
            role: ADMIN,
            powers: [verbs::START, verbs::CANCEL, verbs::TAKE]
                .into_iter()
                .map(|v| act_power_name(v.as_str()).expect("train admin act power"))
                .collect(),
        },
        RolePreset {
            role: MEMBER,
            powers: vec![
                verbs::READ,
                verbs::LIST,
                act_power_name(verbs::READ.as_str()).expect("train.power.read"),
                act_power_name(verbs::LIST.as_str()).expect("train.power.list"),
            ],
        },
    ]
}
