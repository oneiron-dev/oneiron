//! The declaration of the ranked search: everything the core carries it by. Data only.

use crate::body::CODE_VIEW;
use crate::effort_plan::{DEFAULT_HALF_LIFE_DAYS, Effort, HALF_LIFE_DAYS_BY_KIND};
use crate::forms::names as form;
use crate::reply_presentation::READER_TOKEN_BUDGET;
use crate::{
    EFFECT_FLOOR_PROBE_ROWS, EFFECT_PLAN_ROWS, EFFECT_QUESTION_ROWS, EFFECT_RUN_ROWS, HOOK_KEEP_RUN,
    PACK, arms, experiment, keys, kinds, verbs, words,
};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{Callers, EffectDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, Undo, VerbPattern, VerbSelector, WorkDecl};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER, STEWARD};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::{
    BodyForm, Declaration, FileDecl, PlaceFrom, RolePreset, ShownTo, VerbDecl, VerbMark, Version,
    Words,
};
use std::collections::BTreeMap;

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 20, 0);

/// How many rows a reply serves by default: 0, no cut of rows. They are served best first until the reader's budget is
/// full, their list ends or the ceiling of the code is met.
pub const ROWS_DEFAULT: i64 = 0;
/// The longest a row's words are served whole by default, in o200k_base tokens; a longer row is served as a passage.
pub const PASSAGE_TOKENS: i64 = 256;
/// The depth of each list in the merge (the design's 3.3, ARCH-0004 `#merge-rule-ruling`).
pub const FUSION_LIST_DEPTH: i64 = 80;
/// The pair measured for the OLD ENGINE'S embedder, in hundredths: 0.30 weak, 0.50 strong (old
/// `oneiron-base/src/config.rs` 255 to 297; `evidence_floors::EvidenceFloors::default`). `recall.floor` ships with no
/// pair at all: this one is what a vault that reads by that embedder sets for its space.
pub const FLOOR_WEAK: i64 = 30;
pub const FLOOR_STRONG: i64 = 50;
/// The entry of a map key that holds the value for anything the map does not name.
pub const DEFAULT_ENTRY: &str = "default";
/// `recall.prune`, `recall.runs.keep_for` and `recall.prune.every` are available. Capture stays
/// off by default until Decision D6 permits `recall.keep_run` to enqueue work after a held-row read.
pub const CAPTURE_RUNS: bool = false;
/// Days of local history retained by `recall.prune` unless the caller overrides it.
pub const RUNS_KEEP_FOR: i64 = 30;
/// The value of `recall.reader_budget` that skips ranked search.
pub const NO_SEARCH: &str = "none";
/// The two values of `recall.inside_default`: an ask that names no place looks wherever its asker reads (the default), or
/// inside the place of its act.
pub const EVERYTHING: &str = "everything";
pub const FRAME_PLACE: &str = "frame_place";

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Why a run row stays on the machine that ranked (the brief's section 2): it measures that machine's ask, and each
/// machine prunes its own rows.
pub const RUN_ROWS_STAY: &str = "a run row measures one machine's ask; each machine prunes its own rows";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.verbs = declared_verbs();
    d.verb_marks = vec![
        (verbs::ASK, VerbMark::RequiresReadSight),
        (verbs::PREWARM, VerbMark::RequiresReadSight),
        (verbs::PREWARM, VerbMark::ReadBeside),
        (verbs::STATS, VerbMark::RequiresReadSight),
        (verbs::STEP, VerbMark::RequiresReadSight),
        (verbs::OP_RERANK, VerbMark::RequiresReadSight),
        (verbs::OP_DIFFUSE, VerbMark::RequiresReadSight),
        (verbs::OP_DIVERSIFY, VerbMark::RequiresReadSight),
        (verbs::OP_EXPAND, VerbMark::RequiresReadSight),
    ];
    // A plan names another pack's read, and holds programs: both are asked as the asker, never under this pack's Grant.
    // In a run the experiment loop makes, the asker is everybody on its way, this pack too (`grant_asked`, below).
    d.runs_caller_program = vec![verbs::ASK, verbs::STEP, verbs::PLAN_RUN];
    d.keys = declared_keys();
    // The run rows (RANK-N1, answered by the core: a hook after a read may enqueue its own work). A plain table of
    // its own, no reader rule: the rows go to this pack's body only. The hook after `recall.ask` enqueues one piece
    // of the work `recall.run.record`, holding the ask's act id only; the core runs it once as the pack's own act,
    // at the ask's place, under the pack's own Grant. The work writes one row and sends nothing: it reaches no
    // guarded effect, and a second try writes the same row again.
    d.kinds = vec![
        KindDecl::new(kinds::RUN, kinds::TABLE_RUN, Shape::Table)
            .stays_on_one_machine(RUN_ROWS_STAY),
        KindDecl::new(kinds::OUTCOME, kinds::TABLE_OUTCOME, Shape::Table)
            .stays_on_one_machine(RUN_ROWS_STAY),
        plan_kind(),
        // No reader rule: the rows go to this pack's body only, which answers a read by the record they name or not at
        // all.
        KindDecl::new(kinds::PLAN_INDEX, kinds::TABLE_PLAN_INDEX, Shape::Table),
        question_kind(kinds::QUESTION),
        question_kind(kinds::QUESTION_ANSWER),
        KindDecl::new(kinds::FLOOR_PROBE, kinds::TABLE_FLOOR_PROBE, Shape::Table),
    ];
    d.effects = [EFFECT_RUN_ROWS, EFFECT_PLAN_ROWS, EFFECT_QUESTION_ROWS, EFFECT_FLOOR_PROBE_ROWS]
        .map(|name| EffectDecl { name, guarded: false })
        .to_vec();
    d.work = vec![WorkDecl { may_be_taken_again: true, ..WorkDecl::new(verbs::RUN_RECORD) }];
    d.hooks = vec![HookDecl {
        name: HOOK_KEEP_RUN,
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(verbs::ASK)], keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Enqueue],
    }];
    d.ports_filled = vec![experiment::TARGET];
    // Its one kind of work. And what a run of a plan on a kept question is judged by, for everybody on the way of a run
    // holds what it asks: the three entries; the core's read power, under which they are given the versions and the
    // question; the read a program of a plan runs through. A read of another pack that a plan names is the Owner's to
    // give.
    d.grant_asked = GrantAsked {
        powers: [
            verbs::RUN_RECORD,
            verbs::PLAN_MAKE,
            verbs::PLAN_RUN,
            verbs::PLAN_COMPARE,
            READ,
            CODE_VIEW,
        ]
        .into(),
    };
    d.words = Words {
        purposes: [
            crate::RUN_PURPOSE,
            crate::OUTCOME_PURPOSE,
            crate::PLAN_PURPOSE,
            crate::PLAN_VERSION_PURPOSE,
        ]
        .map(|purpose| Name::new(purpose.as_str()))
        .to_vec(),
        receipt_words: words::RECEIPT.to_vec(),
        error_words: words::ERRORS.to_vec(),
        // Anyone who can ask can also report on or drop a run. Only the Steward preset includes
        // pruning a whole place; the Owner already has every power.
        role_presets: [MEMBER, STEWARD, DELEGATE]
            .map(|role| {
                let mut powers = reads();
                powers.extend([
                    verbs::PLAN_SAVE,
                    verbs::QUESTION_PUT,
                    verbs::FLOOR_CALIBRATE,
                    verbs::OUTCOME_PUT,
                    verbs::RUN_DROP,
                ]);
                if role == STEWARD {
                    powers.push(verbs::PRUNE);
                }
                RolePreset { role, powers }
            })
            .to_vec(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// One version of a saved plan: a record written once. No index holds it: it is how a question is searched, and no answer
/// to one. An erase of it takes its row of the index too, so that row stands where its record does.
pub(crate) fn plan_kind() -> KindDecl {
    KindDecl {
        erased_with: vec![kinds::PLAN_INDEX, KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kinds::PLAN, TABLE_RECORD, Shape::Record)
    }
}

/// A kept question, or what a plan served for one: a record written once. No index holds it: it is no answer to a
/// question.
pub(crate) fn question_kind(kind: Name) -> KindDecl {
    KindDecl {
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        ..KindDecl::new(kind, TABLE_RECORD, Shape::Record)
    }
}

/// The reads shared by all three presets, including a run's explanation and each arm by itself.
fn reads() -> Vec<Name> {
    [
        verbs::ASK,
        verbs::PREWARM,
        verbs::STATS,
        verbs::STEP,
        verbs::PLAN_GET,
        verbs::EXPLAIN,
    ]
    .into_iter()
    .chain([
            verbs::OP_RERANK,
            verbs::OP_DIFFUSE,
            verbs::OP_DIVERSIFY,
            verbs::OP_EXPAND,
        ])
        .chain(arms::ALL)
    .collect()
}

/// The reads: two searches, the saved plans, and the arms. Each acts at the place its input names and shows to the caller
/// and the audience the frame lists: the view then narrows to what each of them may read. A repeat reads again (a read
/// keeps no answer). And a save, at the place its input names, undone by a save: the version before it, saved again, is
/// the newest again. A question is kept at the place its input names and goes with its rows. The three entries of the
/// port `experiment.target` act at the campaign's place: the place is the call's.
fn declared_verbs() -> Vec<VerbDecl> {
    let read = |name, input, output| VerbDecl {
        place: PlaceFrom::Input,
        shows_to: ShownTo::Input { people: true, contacts: true },
        answer_not_kept: true,
        ..VerbDecl::read(name, input, output)
    };
    let searches = [(verbs::ASK, form::ASK_ARGS), (verbs::STEP, form::STEP_ARGS)];
    let searches = searches.map(|(name, input)| read(name, input, form::REPLY));
    let prewarm = read(verbs::PREWARM, form::PREWARM_ARGS, form::PREWARM_REPLY);
    let stats = read(verbs::STATS, form::STATS_ARGS, form::STATS_REPLY);
    let arms = arms::ALL.map(|name| read(name, form::ARM_ASKED, form::ARM_ROWS));
    let record = VerbDecl::write(verbs::RUN_RECORD, form::RUN_WORK, form::RUN_ROW, STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_RUN_ROWS]);
    let record = VerbDecl { callers: Callers::CoreOnly, ..record };
    let explain = VerbDecl {
        place: PlaceFrom::Input,
        answer_not_kept: true,
        ..VerbDecl::read(verbs::EXPLAIN, form::EXPLAIN_ARGS, form::EXPLAIN_REPLY)
    };
    let telemetry = [
        (verbs::OUTCOME_PUT, form::OUTCOME_PUT_ARGS, form::OUTCOME_PUT_DONE),
        (verbs::RUN_DROP, form::RUN_DROP_ARGS, form::RUN_DROP_DONE),
        (verbs::PRUNE, form::PRUNE_ARGS, form::PRUNE_DONE),
    ]
    .map(|(name, input, output)| VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            name,
            input,
            output,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[EFFECT_RUN_ROWS],
        )
    });
    let save = VerbDecl::write(
        verbs::PLAN_SAVE,
        form::PLAN_SAVE_ARGS,
        form::PLAN_SAVED,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: verbs::PLAN_SAVE },
        &[EFFECT_PLAN_ROWS],
    );
    let save = VerbDecl { place: PlaceFrom::Input, ..save };
    let plans = read(verbs::PLAN_GET, form::PLAN_GET_ARGS, form::PLANS);
    let of_questions = |name, input, output| {
        let (class, effects) = (REVERSIBLE_WORK, &[EFFECT_QUESTION_ROWS]);
        VerbDecl::write(name, input, output, class, Undo::Unstated, effects)
    };
    let question = of_questions(
        verbs::QUESTION_PUT,
        form::QUESTION_PUT_ARGS,
        form::QUESTION_KEPT,
    );
    let question = VerbDecl {
        place: PlaceFrom::Input,
        ..question
    };
    let calibrate = VerbDecl::write(
        verbs::FLOOR_CALIBRATE,
        form::FLOOR_CALIBRATE_ARGS,
        form::FLOOR_PROBE_ROW,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[EFFECT_FLOOR_PROBE_ROWS],
    );
    let calibrate = VerbDecl {
        place: PlaceFrom::Input,
        ..calibrate
    };
    let target = |verb: VerbDecl, operation| verb.filling(experiment::TARGET, operation);
    let make = VerbDecl::read(verbs::PLAN_MAKE, experiment::MAKE_REQUEST, experiment::MADE);
    let run = of_questions(verbs::PLAN_RUN, experiment::RUN_REQUEST, experiment::RAN);
    let compare = VerbDecl::read(
        verbs::PLAN_COMPARE,
        experiment::COMPARE_REQUEST,
        experiment::COMPARE_BYTES,
    );
    let entries = [
        target(make, experiment::MAKE),
        target(run, experiment::RUN),
        target(compare, experiment::COMPARE),
    ];
    searches
        .into_iter()
        .chain([prewarm, stats])
        .chain([
            read(verbs::OP_RERANK, form::OP_RERANK_ARGS, form::OP_ITEMS_REPLY),
            read(verbs::OP_DIFFUSE, form::OP_DIFFUSE_ARGS, form::OP_ITEMS_REPLY),
            read(verbs::OP_DIVERSIFY, form::OP_DIVERSIFY_ARGS, form::OP_ITEMS_REPLY),
            read(verbs::OP_EXPAND, form::OP_EXPAND_ARGS, form::OP_EXPAND_REPLY),
        ])
        .chain(arms)
        .chain([record, explain, save, plans, question, calibrate])
        .chain(telemetry)
        .chain(entries)
        .collect()
}

/// The keys. Each is NORMAL: a preference that refuses nothing (the brief's ruling (a)). Each is honoured by the
/// body; a key nothing honours yet is not declared (`NOTES.md`).
fn declared_keys() -> Vec<KeyDecl> {
    let people = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    let key = |name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable).at(&people);
    vec![
        key(keys::EFFORT_DEFAULT, Value::Name(Name::new(Effort::default().name()))),
        key(keys::EFFORT_PLANS, map([])),
        key(keys::ROWS_DEFAULT, Value::Int(ROWS_DEFAULT)),
        key(keys::READER_BUDGET, map([(DEFAULT_ENTRY.to_owned(), Value::Int(READER_TOKEN_BUDGET as i64))])),
        key(keys::PASSAGE_TOKENS, Value::Int(PASSAGE_TOKENS)),
        key(keys::FUSION_LIST_DEPTH, Value::Int(FUSION_LIST_DEPTH)),
        // No pair for any space: what a score is worth is measured embedder by embedder.
        key(keys::FLOOR, map([])),
        key(keys::DECAY_HALF_LIFE, half_lives_today()),
        key(keys::BLEND_WEIGHTS, seed_weights()),
        key(keys::DECAY_ACCESS, access_today()),
        key(keys::CAPTURE_RUNS, Value::Bool(CAPTURE_RUNS)),
        key(keys::RUNS_KEEP_FOR, Value::Int(RUNS_KEEP_FOR)),
        key(keys::PRUNE_EVERY, Value::Int(24)),
        key(keys::INSIDE_DEFAULT, Value::Name(Name::new(EVERYTHING))),
    ]
}

fn map(entries: impl IntoIterator<Item = (String, Value)>) -> Value {
    Value::Map(entries.into_iter().collect::<BTreeMap<_, _>>())
}

/// One pair of floors as an entry of `recall.floor` holds it, in hundredths.
pub fn floor_pair(weak: i64, strong: i64) -> Value {
    map([("weak".to_owned(), Value::Int(weak)), ("strong".to_owned(), Value::Int(strong))])
}

/// The five seed weights of the blend in thousandths (old `oneiron-contracts/src/retrieval_telemetry.rs` 76 to 86).
fn seed_weights() -> Value {
    let seed = crate::linear_blend::BlendWeights::seed();
    let thousandths = |weight: f32| Value::Int((weight * 1000.0).round() as i64);
    map([
        ("relevance".to_owned(), thousandths(seed.relevance)),
        ("recency".to_owned(), thousandths(seed.recency)),
        ("salience".to_owned(), thousandths(seed.salience)),
        ("confidence".to_owned(), thousandths(seed.confidence)),
        ("gravity".to_owned(), thousandths(seed.gravity)),
    ])
}

/// Today's read-side decay of a claim (old `oneiron-verb-wire/src/claim/decay.rs` 1 to 17).
fn access_today() -> Value {
    use crate::claim_decay::{ACCESS_FACTOR_FLOOR, DURABLE_HALF_LIFE_DAYS, EPHEMERAL_HALF_LIFE_DAYS, STANDARD_HALF_LIFE_DAYS};
    map([
        ("durable_days".to_owned(), Value::Int(DURABLE_HALF_LIFE_DAYS as i64)),
        ("standard_days".to_owned(), Value::Int(STANDARD_HALF_LIFE_DAYS as i64)),
        ("ephemeral_days".to_owned(), Value::Int(EPHEMERAL_HALF_LIFE_DAYS as i64)),
        ("floor".to_owned(), Value::Int((ACCESS_FACTOR_FLOOR * 1000.0).round() as i64)),
    ])
}

/// Today's half-lives in whole days (old `pipeline/types.rs` 49 to 85); `default` for a kind not listed.
fn half_lives_today() -> Value {
    let listed = HALF_LIFE_DAYS_BY_KIND.iter().map(|&(kind, days)| (kind.to_owned(), Value::Int(days as i64)));
    map(listed.chain([(DEFAULT_ENTRY.to_owned(), Value::Int(DEFAULT_HALF_LIFE_DAYS as i64))]))
}
