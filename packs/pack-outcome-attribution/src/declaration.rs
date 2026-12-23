//! The declaration of the attribution pack (the brief's section 2): data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, keys, kinds, others, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::schedule::JobDecl;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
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
/// When an archive is asked for: under this lower bound, per mille, after this many outcomes; a lower count only
/// brings the question earlier, and a count below one reads as one (G207).
pub const RETIRE_UNDER: i64 = 250;
pub const RETIRE_AFTER: i64 = 5;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // The end of a try. `correction.record` is a table read by the readers of its sources, which the core tells no
    // hearer; `skills.load` and `skills.skill` wait for the pack `skills` (NOTES.md).
    d.hears = vec![others::TASKS_RESULT];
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
    // The Grant it asks for itself: the two entries only the core calls, the read its entry that hears makes
    // (`memory.read`), and every nested call on the way (`tasktype.of` and `tasks.get` from the entry that hears and
    // from `attribution.judge`, `tasks.ask` from
    // `attribution.retire.propose`: each holder on the way of a nested call must hold its power).
    let powers = [verbs::HEARD, verbs::RANK, others::TASKTYPE_OF, others::TASKS_GET, others::TASKS_ASK, core_pack_api::decls::grant::powers::READ];
    d.grant_asked = GrantAsked { powers: powers.into_iter().collect() };
    d
}

/// A use and a judgment are derived: read by the readers of their sources and reached by an erase of any of them.
/// The brief's estimate is no row: it is folded at each read from the judgments the reader is shown, so nothing of
/// it stays after an erase and no key an erase closed is written again. The question's row holds an ask's id and
/// nothing of the evidence, and is written from no row: an erase of a judged try never closes its key, so the
/// question can be asked again (read by anyone in its place). The lesson and the pattern (Claims) come with the
/// code that states them (NOTES.md).
fn declared_kinds() -> Vec<KindDecl> {
    let derived = |name: Name| KindDecl::new(name.clone(), name, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let question = KindDecl::new(kinds::RETIRE, kinds::RETIRE, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    vec![derived(kinds::USE).both_stand(), derived(kinds::JUDGMENT).both_stand(), question]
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
        // No verb brings a person's withdrawn label back: a judge after it writes the rule tier's judgment.
        write(verbs::JUDGE_WITHDRAW, form::WITHDRAW_ARGS, form::JUDGED, Undo::Unstated),
        write(verbs::LABEL, form::LABEL_ARGS, form::JUDGED, Undo::Unstated),
        write(verbs::RETIRE_PROPOSE, form::RETIRE_ARGS, form::RETIRE_ASKED, Undo::Unstated),
        VerbDecl::read(verbs::RELIABILITY, form::RELIABILITY_ASKED, form::RELIABILITY_ANSWER),
        VerbDecl::read(verbs::OUTCOMES, form::OUTCOMES_ASKED, form::OUTCOMES_SEEN),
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
        int(keys::RETIRE_UNDER, RETIRE_UNDER),
        int(keys::RETIRE_AFTER, RETIRE_AFTER),
    ]
}

/// Member holds the two reads; Steward also witnesses and judges; Admin also labels, withdraws and asks the retire
/// question (the Owner holds every power by his own proof). The lesson's verbs come with their code (G99).
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, MEMBER, STEWARD};
    let reads = [verbs::RELIABILITY, verbs::OUTCOMES];
    let steward = [verbs::WITNESS, verbs::WITNESS_RETRACT, verbs::JUDGE];
    let admin = [verbs::LABEL, verbs::JUDGE_WITHDRAW, verbs::RETIRE_PROPOSE];
    vec![
        RolePreset { role: MEMBER, powers: reads.to_vec() },
        RolePreset { role: STEWARD, powers: reads.clone().into_iter().chain(steward.clone()).collect() },
        RolePreset { role: ADMIN, powers: reads.into_iter().chain(steward).chain(admin).collect() },
    ]
}
