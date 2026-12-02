//! The declaration of the attribution pack (the brief's section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, others, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::TABLE_CLAIM;
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Below this confidence (per mille) a judgment is held as unclear (`attribution.unclear.under`).
pub const UNCLEAR_UNDER: i64 = 600;
/// Where an estimate starts when the origin of what it is about is not known here: [successes, failures]
/// (`attribution.prior.unvetted`).
pub const PRIOR_UNVETTED: [i64; 2] = [1, 1];
/// How much an uncertain skill is preferred when skills are ranked, per mille (`attribution.pick.explore`).
pub const PICK_EXPLORE: i64 = 250;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hears = vec![others::TASKS_RESULT, others::CORRECTION_RECORD, others::SKILLS_LOAD, others::SKILLS_SKILL];
    // The entry that hears judges each ended try in the commit that acknowledges it (G2 has landed), so the brief's
    // daily sweep has nothing left to do; it and the miner are declared with the code that runs them (NOTES.md).
    d.jobs = vec![JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD)];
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
    ]
}

/// Every key is NORMAL and sits at the vault (brief section 9, ruling (a): a score gives no power). Only the keys
/// the code reads are declared; the brief's others come with the code that reads them (NOTES.md).
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    let [s, f] = PRIOR_UNVETTED;
    let prior = Value::List(vec![Value::Int(s), Value::Int(f)]);
    vec![
        int(keys::UNCLEAR_UNDER, UNCLEAR_UNDER),
        KeyDecl::new(keys::PRIOR_UNVETTED, prior.clone(), prior, CompareRule::NotComparable),
        int(keys::PICK_EXPLORE, PICK_EXPLORE),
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
