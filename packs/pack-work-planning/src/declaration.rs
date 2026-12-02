//! The declaration of the work-planning pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, jobs, keys, kinds, leans_on, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut, PayerLine, PlaceFrom, Quote, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models: what a plan, a launch and a team are.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The unit a launch's quote is stated in: the unit of the model hub's lines.
// NAMES[model-routing]
pub const UNIT_MICRO_USD: Name = Name::new("model.unit.micro_usd");

/// Today's values, the defaults of the keys. Each is read from the old engine's code; a fraction is per mille.
pub mod defaults {
    /// The width check's threshold (the old `task.fanout.check_threshold`): a launch of more runs is marked wide.
    pub const WIDE_ABOVE: i64 = 1_000;
    /// The old planner's seeds (`planner.rs`): solo's floor 0.70, the margin 0.05, the big plan's width 16.
    pub const SOLO_FLOOR: i64 = 700;
    pub const SOLO_MARGIN: i64 = 50;
    pub const BIG_PLAN_WIDTH: i64 = 16;
    /// Once a day.
    pub const FIT_EVERY_MS: u64 = 86_400_000;
    /// The old payoff table's exploration bonus 0.25, a pattern file's prior of 2 runs at a mean of 0.65.
    pub const SHAPE_EXPLORE: i64 = 250;
    pub const SHAPE_PRIOR_RUNS: i64 = 2;
    pub const SHAPE_PRIOR_MEAN: i64 = 650;
    /// The old planner card's bound on the models of one ask.
    pub const SHAPE_MODELS_MAX: i64 = 32;
    /// The old market's bounty share 0.2.
    pub const MARKET_BOUNTY_SHARE: i64 = 200;
    /// The old team rows' bound on a reference or a revision name.
    pub const REF_BYTES_MAX: i64 = 256;
    /// The old composer's bounds (`task_verb/compose.rs`): a one-line ask of 2,000 bytes, a written brief of 8,000
    /// bytes, 16 references to read first.
    pub const LINE_BYTES_MAX: i64 = 2_000;
    pub const BRIEF_BYTES_MAX: i64 = 8_000;
    pub const READ_FIRST_MAX: i64 = 16;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The fit stays on the machine that observed it: the job runs on every machine and may be taken again.
    d.jobs = vec![JobDecl::new(jobs::FIT, When::Setting(keys::FIT_EVERY)).may_be_taken_again()];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its job, the read of the rows the job reads, and the two verbs of other
    // packs its nested calls reach (every holder on the way of a nested call must hold the inner power).
    d.grant_asked = GrantAsked { powers: [jobs::FIT, powers::READ, leans_on::TASKS_CREATE, leans_on::DISPATCH_SPAWN].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. A plan is a record of Memory's and a workflow an entity of Memory's: an erase reaches both with this
/// body switched off. Every other kind is a plain table of the pack's own, written from a row of Memory (a plan's
/// rows from the plan, a team's from its task), read by the readers of that source and gone with its erase.
fn declared_kinds() -> Vec<KindDecl> {
    let mut plan = KindDecl::new(kinds::PLAN, TABLE_RECORD, Shape::Record);
    plan.indexed = Indexed { words: false, vector: false, graph: false };
    plan.erased_with = vec![kinds::MARK, kinds::LAUNCH, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut workflow = KindDecl::new(kinds::WORKFLOW, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    workflow.indexed = Indexed { words: true, vector: false, graph: false };
    workflow.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let from_a_source = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![plan, from_a_source(kinds::MARK), from_a_source(kinds::LAUNCH), from_a_source(kinds::TEAM), from_a_source(kinds::BALLOT), workflow]
}

/// The verbs. Every one acts at the call's place and reaches the one effect `plan.rows`; none reaches a guarded
/// effect and none leaves the vault.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &[EFFECT_ROWS]);
    let by = |verb: Name| Undo::ByVerb { verb };
    // A launch states its quote and its payer in the frame of the call: the hold on the line is the one hard bound.
    let launches = |name: Name, input: Name| VerbDecl {
        losses: vec![Loss::MoneyLeaving],
        place: PlaceFrom::Call,
        money: Some(MoneyOut { quote: Quote::Input { unit: UNIT_MICRO_USD }, payer: PayerLine::Input }),
        ..write(name, input, form::LAUNCHED, Undo::Unstated)
    };
    vec![
        VerbDecl::read(verbs::SHAPE, form::SHAPE_ARGS, form::SHAPES),
        write(verbs::CUT, form::CUT_ARGS, form::CUT, by(verbs::WITHDRAW)),
        // A withdrawn plan is cut again by the same cut: another plan row is not needed, the cut answers anew.
        write(verbs::WITHDRAW, form::PLAN_REF, form::WITHDRAWN, Undo::Unstated),
        // The tasks an apply made are taken back by `tasks.cancel`, a verb of another pack: no way named.
        write(verbs::APPLY, form::PLAN_REF, form::APPLIED, Undo::Unstated),
        VerbDecl::read(verbs::GET, form::PLAN_REF, form::PLAN_SEEN),
        VerbDecl::read(verbs::FORECAST, form::FORECAST_ARGS, form::FORECAST_SEEN),
        launches(verbs::LAUNCH, form::LAUNCH_ARGS),
        write(verbs::TEAM_START, form::TEAM_START_ARGS, form::TEAM_STARTED, Undo::Unstated),
        write(verbs::TEAM_VOTE, form::VOTE_ARGS, form::BALLOT_PUT, by(verbs::TEAM_VOTE)),
        write(verbs::TEAM_SUBMIT, form::SUBMIT_ARGS, form::BALLOT_PUT, by(verbs::TEAM_SUBMIT)),
        write(verbs::TEAM_RECORD, form::RECORD_ARGS, form::RECORDED, Undo::Unstated),
        VerbDecl::read(verbs::TEAM_GET, form::TEAM_REF, form::TEAM_SEEN),
        write(verbs::WORKFLOW_SAVE, form::WORKFLOW_SAVE_ARGS, form::WORKFLOW_SAVED, by(verbs::WORKFLOW_SAVE)),
        VerbDecl::read(verbs::WORKFLOW_GET, form::WORKFLOW_REF, form::WORKFLOW_SEEN),
        launches(verbs::WORKFLOW_RUN, form::WORKFLOW_RUN_ARGS),
        // The job is also a verb of its name: a fit is worked out again from the same rows, so it names no way back.
        write(jobs::FIT, form::FIT_ARGS, form::FITTED, Undo::Unstated),
    ]
}

/// The Setting keys: every one a default that is today's value.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let places = [PlaceKind::Vault, PlaceKind::Project];
    let steers = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable).at(&places);
    let daily = Trigger::Every { period_ms: FIT_EVERY_MS, first: None }.to_value();
    vec![
        // RISKY: the threshold marks the one check that holds in every mode before a launch spends. A smaller
        // threshold checks more launches. Only the Owner, or a Grant of his that names the key, changes it.
        KeyDecl::new(keys::WIDE_ABOVE, Value::Int(WIDE_ABOVE), Value::Int(0), CompareRule::SmallerIsStricter).at(&places).risky(),
        steers(keys::SOLO_FLOOR, SOLO_FLOOR),
        steers(keys::SOLO_MARGIN, SOLO_MARGIN),
        steers(keys::BIG_PLAN_WIDTH, BIG_PLAN_WIDTH),
        KeyDecl::new(keys::FIT_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![jobs::FIT], waits_cleared: Vec::new() }),
        steers(keys::SHAPE_EXPLORE, SHAPE_EXPLORE),
        steers(keys::SHAPE_PRIOR_RUNS, SHAPE_PRIOR_RUNS),
        steers(keys::SHAPE_PRIOR_MEAN, SHAPE_PRIOR_MEAN),
        steers(keys::SHAPE_MODELS_MAX, SHAPE_MODELS_MAX),
        steers(keys::MARKET_BOUNTY_SHARE, MARKET_BOUNTY_SHARE),
        steers(keys::REF_BYTES_MAX, REF_BYTES_MAX),
        steers(keys::LINE_BYTES_MAX, LINE_BYTES_MAX),
        steers(keys::BRIEF_BYTES_MAX, BRIEF_BYTES_MAX),
        steers(keys::READ_FIRST_MAX, READ_FIRST_MAX),
    ]
}

/// Who gets the pack's verbs: an admin, a member and a delegate (an agent's Grant) at their projects; a guest reads.
/// The Owner holds every power. The power `plan.cut` on an agent's Grant is what lets an agent plan: no switch.
fn role_presets() -> Vec<RolePreset> {
    let all: Vec<Name> = verbs::WRITES.iter().chain(verbs::READS).cloned().collect();
    let mut presets: Vec<RolePreset> = [roles::ADMIN, roles::MEMBER, roles::DELEGATE].into_iter().map(|role| RolePreset { role, powers: all.clone() }).collect();
    presets.push(RolePreset { role: roles::GUEST, powers: verbs::READS.to_vec() });
    presets
}
