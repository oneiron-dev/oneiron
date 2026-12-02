//! The declaration of the attribution pack (the brief's section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, jobs, keys, kinds, others, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The sweep's cadence: one day (the brief's `attribution.sweep.every`).
pub const DAY_MS: u64 = 86_400_000;
/// One pass of the sweep (old `skill_attribution/sweep.rs`): outcomes, receipts read in one chunk, skills.
pub const SWEEP_PAGE: i64 = 32;
pub const SWEEP_RECEIPT_CHUNK: i64 = 1024;
pub const SWEEP_SKILL_PAGE: i64 = 256;
/// Below this confidence (per mille) a judgment is held as unclear.
pub const UNCLEAR_UNDER: i64 = 600;
/// Where a new skill's estimate starts by its origin: [successes, failures].
pub const PRIOR_VETTED: [i64; 2] = [3, 1];
pub const PRIOR_HUMAN: [i64; 2] = [2, 1];
pub const PRIOR_UNVETTED: [i64; 2] = [1, 1];
pub const PRIOR_GENERATED: [i64; 2] = [1, 2];
/// How much an uncertain skill is preferred when skills are ranked, per mille.
pub const PICK_EXPLORE: i64 = 250;
/// When an archive is asked for: under this mean (per mille), after this many outcomes (at least 1).
pub const RETIRE_UNDER: i64 = 250;
pub const RETIRE_AFTER: i64 = 5;
/// Corrections that make a pattern; seconds after a "no" before the same one is proposed again (14 days).
pub const PATTERN_TIMES: i64 = 3;
pub const PATTERN_AFTER_NO: i64 = 1_209_600;
/// How credit passes to the skill a used skill was made from, per mille for each step.
pub const LINEAGE_SHARE: i64 = 500;
/// Rejections in a row that make one triage question; receipts it carries.
pub const TRIAGE_REJECTIONS: i64 = 3;
pub const TRIAGE_MAX_RECEIPTS: i64 = 16;
/// The size of one lesson's text (old `actor_claims/setting_keys.rs`: floor 128, ceiling 16,384).
pub const LESSON_NOTE_BYTES: i64 = 1024;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hears = vec![others::CORRECTION_RECORD, others::SKILLS_LOAD, others::SKILLS_SKILL];
    d.jobs = vec![
        JobDecl::new(jobs::SWEEP, When::Setting(keys::SWEEP_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(jobs::MINE, When::Setting(keys::SWEEP_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD),
    ];
    d.ports_filled = vec![others::SKILLS_RANK];
    d.words = Words {
        purposes: purposes::ALL.to_vec(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant it asks for itself (the brief's section 2): its own writes and jobs at the vault, the entries only the
    // core calls, the reads its entries make (`memory.read`), and the nested calls of other packs.
    let own = [
        verbs::WITNESS,
        verbs::JUDGE,
        verbs::LABEL,
        verbs::PROJECT,
        verbs::LESSON_PROPOSE,
        verbs::PROPOSE,
        verbs::RETIRE_PROPOSE,
        verbs::RANK,
        verbs::HEARD,
        jobs::SWEEP,
        jobs::MINE,
    ];
    let nested = [others::SKILLS_SAVE, others::TASKS_ASK, others::PERSONA_PROPOSE, others::TASKTYPE_OF];
    d.grant_asked = GrantAsked { powers: own.into_iter().chain(nested).chain([core_pack_api::decls::grant::powers::READ]).collect() };
    d
}

/// Every row is derived: read by the readers of its sources and reached by an erase of any of them. The lesson and the
/// pattern are Claims in the design (held at birth, G99); a body states a claim through Memory's move.
fn declared_kinds() -> Vec<KindDecl> {
    let derived = |name: Name| KindDecl::new(name.clone(), name, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let mut lesson = KindDecl::new(kinds::LESSON, TABLE_CLAIM, Shape::Claim);
    lesson.indexed = Indexed { words: true, vector: false, graph: true };
    let pattern = KindDecl::new(kinds::PATTERN, TABLE_CLAIM, Shape::Claim);
    vec![derived(kinds::USE), derived(kinds::JUDGMENT), derived(kinds::RELIABILITY), lesson, pattern]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &fx);
    let by = |verb: Name| Undo::ByVerb { verb };
    let core_only = |verb: VerbDecl| VerbDecl { callers: Callers::CoreOnly, ..verb };
    vec![
        write(verbs::WITNESS, form::WITNESS_ARGS, form::WITNESSED, by(verbs::WITNESS_RETRACT)),
        write(verbs::WITNESS_RETRACT, form::RETRACT_ARGS, form::WITNESSED, by(verbs::WITNESS)),
        write(verbs::JUDGE, form::JUDGE_ARGS, form::JUDGED, by(verbs::JUDGE_WITHDRAW)),
        write(verbs::JUDGE_WITHDRAW, form::WITHDRAW_ARGS, form::JUDGED, by(verbs::JUDGE)),
        write(verbs::LABEL, form::LABEL_ARGS, form::JUDGED, Undo::Unstated),
        write(verbs::PROJECT, form::PROJECT_ARGS, form::PROJECTED, by(verbs::PROJECT)),
        write(verbs::LESSON_PROPOSE, form::LESSON_ARGS, form::LESSON_PROPOSED, Undo::Unstated),
        write(verbs::PROPOSE, form::PROPOSE_ARGS, form::PROPOSED, Undo::Unstated),
        write(verbs::RETIRE_PROPOSE, form::RETIRE_ARGS, form::RETIRE_ASKED, Undo::Unstated),
        VerbDecl::read(verbs::RELIABILITY, form::RELIABILITY_ASKED, form::RELIABILITY_ANSWER),
        VerbDecl::read(verbs::OUTCOMES, form::OUTCOMES_ASKED, form::OUTCOMES_SEEN),
        VerbDecl::read(verbs::LESSONS, form::LESSONS_ASKED, form::LESSONS_SEEN),
        VerbDecl::read(verbs::RANK, form::RANK_REQUEST, form::RANK_ANSWER).filling(others::SKILLS_RANK, others::SKILLS_RANK_SCORE),
        core_only(VerbDecl::write(verbs::HEARD, form::HEARD_ARGS, form::HEARD, STANDING_GRANT_WORK, Undo::Unstated, &fx)),
        write(jobs::SWEEP, form::SWEEP_ARGS, form::SWEPT, Undo::Unstated),
        write(jobs::MINE, form::SWEEP_ARGS, form::SWEPT, Undo::Unstated),
    ]
}

/// Every key is NORMAL and sits at the vault (brief section 9, ruling (a): a score gives no power).
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    let pair = |name: Name, [s, f]: [i64; 2]| {
        let value = Value::List(vec![Value::Int(s), Value::Int(f)]);
        KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable)
    };
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    let every = KeyDecl::new(keys::SWEEP_EVERY, daily.clone(), daily, CompareRule::NotComparable)
        .on_change(ChangeHook { jobs_armed_again: vec![jobs::SWEEP, jobs::MINE], waits_cleared: Vec::new() });
    vec![
        every,
        int(keys::SWEEP_PAGE, SWEEP_PAGE),
        int(keys::SWEEP_RECEIPT_CHUNK, SWEEP_RECEIPT_CHUNK),
        int(keys::SWEEP_SKILL_PAGE, SWEEP_SKILL_PAGE),
        int(keys::UNCLEAR_UNDER, UNCLEAR_UNDER),
        pair(keys::PRIOR_VETTED, PRIOR_VETTED),
        pair(keys::PRIOR_HUMAN, PRIOR_HUMAN),
        pair(keys::PRIOR_UNVETTED, PRIOR_UNVETTED),
        pair(keys::PRIOR_GENERATED, PRIOR_GENERATED),
        int(keys::PICK_EXPLORE, PICK_EXPLORE),
        int(keys::RETIRE_UNDER, RETIRE_UNDER),
        int(keys::RETIRE_AFTER, RETIRE_AFTER),
        int(keys::PATTERN_TIMES, PATTERN_TIMES),
        int(keys::PATTERN_AFTER_NO, PATTERN_AFTER_NO),
        int(keys::LINEAGE_SHARE, LINEAGE_SHARE),
        int(keys::TRIAGE_REJECTIONS, TRIAGE_REJECTIONS),
        int(keys::TRIAGE_MAX_RECEIPTS, TRIAGE_MAX_RECEIPTS),
        KeyDecl::new(keys::LESSON_NOTE_BYTES, Value::Int(LESSON_NOTE_BYTES), Value::Int(LESSON_NOTE_BYTES), CompareRule::SmallerIsStricter),
    ]
}

/// Member holds the three reads; Steward holds witness, judge, project, `lesson.propose`, `propose`; Admin also
/// labels and withdraws (the Owner holds every power by his own proof).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER, STEWARD};
    let reads = [verbs::RELIABILITY, verbs::OUTCOMES, verbs::LESSONS];
    let steward = [verbs::WITNESS, verbs::WITNESS_RETRACT, verbs::JUDGE, verbs::PROJECT, verbs::LESSON_PROPOSE, verbs::PROPOSE];
    let admin = [verbs::LABEL, verbs::JUDGE_WITHDRAW, verbs::RETIRE_PROPOSE];
    vec![
        RolePreset { role: MEMBER, powers: reads.to_vec() },
        RolePreset { role: STEWARD, powers: reads.clone().into_iter().chain(steward.clone()).collect() },
        RolePreset { role: ADMIN, powers: reads.into_iter().chain(steward).chain(admin).collect() },
    ]
}
