//! The declaration of agent-health: data only; the core works on it without the body.

use crate::forms::names as form;
use crate::{EFFECT_HEALTH_ROWS, EFFECT_WAKE_DRAFTER, PACK, keys, kinds, others, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// One day in milliseconds: the default cadence of both jobs (old `HEALTH_REVIEW` ran nightly).
pub const DAY_MS: u64 = 86_400_000;
/// The defaults, read from the old dials (`agent_health/vocabulary.rs`), in whole units: seconds and per mille.
pub const REVIEW_WINDOW_S: i64 = 86_400;
pub const REPEAT: i64 = 3;
pub const FAILED_REPEAT: i64 = 3;
pub const WAITING_PER_MILLE: i64 = 500;
pub const WAITING_AFTER_S: i64 = 600;
pub const SILENT_S: i64 = 1_800;
pub const DENIALS: i64 = 3;
pub const COST_PER_MILLE: i64 = 3_000;
pub const COST_AFTER_RUNS: i64 = 10;
pub const DUPLICATE_MIN_COST: i64 = 2_000;
/// The audit rate, 5 in 100 (the owner's ruling of 1 Oct 2026); its range is 1 to 1000 per mille (G207).
pub const AUDIT_RATE_PER_MILLE: i64 = 50;
/// A style number moved past a fifth (of the older value, or 200 points of a share) makes a card. The 2 Dec switch
/// moved the length by 371, bold by 510 and lists by 215.
pub const STYLE_DRIFT_PER_MILLE: i64 = 200;
/// The hedges counted by default, the study's own examples first.
pub const STYLE_HEDGES: &[&str] = &["i think", "probably", "might", "perhaps", "maybe", "it seems", "i guess", "likely"];
/// The default drafter: the Coach.
pub const COACH: Name = Name::new("coach");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[health-3]: the review in fixed code and the draw are this pack's own jobs; no agent is woken for them.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_HEALTH_ROWS, guarded: false }, EffectDecl { name: EFFECT_WAKE_DRAFTER, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    let every = When::Setting(keys::REVIEW_EVERY);
    d.jobs = vec![
        JobDecl::new(verbs::REVIEW, every.clone()).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(verbs::SEAL_DRAW, every.clone()).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(verbs::STYLE, every).on_the_home_machine().may_be_taken_again(),
    ];
    d.words = Words {
        purposes: vec![Name::parse(crate::audit::SAMPLE.as_str()).expect("a purpose under the pack's name")],
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The two jobs' acts at the vault, the read of its own rows, and the nested calls its verbs make (the brief's
    // section 2): `heal.observe` and `tasks.ask` from the review once their packs answer, `tasks.get` from
    // `health.seal.confess` (the try's doer), `agentdef.list` and `agentdef.made_from` (power `agentdef.get`) and
    // `dispatch.wake` from `health.card.ask`.
    d.grant_asked = GrantAsked {
        powers: [verbs::REVIEW, verbs::SEAL_DRAW, verbs::STYLE, others::IMPORT_READ, core_pack_api::decls::grant::powers::READ, others::HEAL_OBSERVE, others::TASKS_ASK, others::TASKS_GET, others::DISPATCH_WAKE, others::AGENTDEF_GET]
            .into_iter()
            .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A card holds ids, numbers and a state; it is keyed under the agent and goes with the agent's erase; it names
    // its sources and is read only by who may read them (HEALTH-I2: its reader opens the refs under their own Grant).
    let card = KindDecl::new(kinds::CARD, kinds::TABLE_CARD, Shape::Table)
        .goes_with(&[Name::new("people.person")])
        .read_by(ReaderRule::ReadersOfSources)
        .both_stand();
    // The seal's words are a record of Memory's, written once; its check is keyed under it and goes with it.
    let mut seal = KindDecl::new(kinds::SEAL, TABLE_RECORD, Shape::Record);
    seal.erased_with = vec![kinds::CHECK, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let check = KindDecl::new(kinds::CHECK, kinds::TABLE_CHECK, Shape::Table);
    // A style row holds numbers and a model's name, keyed under the agent: it goes with the agent's erase.
    let style = KindDecl::new(kinds::STYLE, kinds::TABLE_STYLE, Shape::Table).goes_with(&[Name::new("people.person")]);
    vec![card, seal, check, style]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_HEALTH_ROWS];
    vec![
        VerbDecl::write(verbs::REVIEW, form::REVIEW_ARGS, form::REVIEWED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::CARD_SETTLE }, &fx),
        VerbDecl::read(verbs::CARDS, form::CARDS_ARGS, form::CARDS),
        VerbDecl::read(verbs::CARD_GET, form::CARD_REF, form::CARD_SEEN),
        VerbDecl::read(verbs::FINDINGS, form::FINDINGS_ARGS, form::FINDINGS),
        // Settling again with another answer undoes a settle.
        VerbDecl::write(verbs::CARD_SETTLE, form::SETTLE_ARGS, form::SETTLED, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::CARD_SETTLE }, &fx),
        // It wakes the drafter by a nested `dispatch.wake` (in the Grant asked) and writes no row of its own: its one
        // effect is that wake; nothing of its own to take back.
        VerbDecl::write(verbs::CARD_ASK, form::CARD_REF, form::CARD_ASKED, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_WAKE_DRAFTER]),
        // A seal is written once; a draw stamps a rate that no later act may change.
        VerbDecl::write(verbs::SEAL_CONFESS, form::CONFESS_ARGS, form::SEALED, REVERSIBLE_WORK, Undo::OneWay, &fx),
        VerbDecl::write(verbs::SEAL_DRAW, form::DRAW_ARGS, form::DRAWN, REVERSIBLE_WORK, Undo::OneWay, &fx),
        // A later completion by another checker stands beside this one.
        VerbDecl::write(verbs::CHECK_COMPLETE, form::COMPLETE_ARGS, form::CHECKED, REVERSIBLE_WORK, Undo::Unstated, &fx),
        // No verb undoes it: a row of numbers is written again by the next run over the same turns, and a settle
        // dismisses a drift's card but takes no row (a run that finds no drift writes rows and no card).
        VerbDecl::write(verbs::STYLE, form::STYLE_ARGS, form::STYLED, REVERSIBLE_WORK, Undo::Unstated, &fx),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // Every key is read by the review or the draw, which run as jobs at the vault: each sits at the vault alone
    // (the guide, part 3: a job reads the values of its one act).
    let vault = [PlaceKind::Vault];
    let int = |name: Name, n: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(n), Value::Int(n), rule).at(&vault);
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    vec![
        KeyDecl::new(keys::REVIEW_ON, Value::Bool(true), Value::Bool(true), CompareRule::NotComparable).at(&vault),
        KeyDecl::new(keys::REVIEW_EVERY, daily.clone(), daily, CompareRule::NotComparable)
            .at(&vault)
            .on_change(ChangeHook { jobs_armed_again: vec![verbs::REVIEW, verbs::SEAL_DRAW], waits_cleared: Vec::new() }),
        int(keys::REVIEW_WINDOW, REVIEW_WINDOW_S, CompareRule::NotComparable),
        int(keys::SIGN_REPEAT, REPEAT, CompareRule::NotComparable),
        int(keys::SIGN_FAILED_REPEAT, FAILED_REPEAT, CompareRule::NotComparable),
        int(keys::SIGN_WAITING, WAITING_PER_MILLE, CompareRule::NotComparable),
        int(keys::SIGN_WAITING_AFTER, WAITING_AFTER_S, CompareRule::NotComparable),
        int(keys::SIGN_SILENT, SILENT_S, CompareRule::NotComparable),
        int(keys::SIGN_DENIALS, DENIALS, CompareRule::NotComparable),
        int(keys::SIGN_COST, COST_PER_MILLE, CompareRule::NotComparable),
        int(keys::SIGN_COST_AFTER_RUNS, COST_AFTER_RUNS, CompareRule::NotComparable),
        int(keys::SIGN_DUPLICATE_MIN_COST, DUPLICATE_MIN_COST, CompareRule::NotComparable),
        KeyDecl::new(keys::CARD_OWNER_COPY, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&vault),
        KeyDecl::new(keys::CARD_DRAFTER, Value::Name(COACH), Value::Name(COACH), CompareRule::NotComparable).at(&vault),
        // Not set: a read gives every card. The strictest gives one: a read of none would say nothing.
        KeyDecl::new(
            keys::CARDS_READ_LIMIT,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&vault),
        int(keys::AUDIT_RATE, AUDIT_RATE_PER_MILLE, CompareRule::NotComparable),
        int(keys::STYLE_DRIFT, STYLE_DRIFT_PER_MILLE, CompareRule::NotComparable),
        KeyDecl::new(keys::STYLE_HEDGES, hedges(), hedges(), CompareRule::NotComparable).at(&vault),
    ]
}

/// The default hedge list as a Setting's value.
pub fn hedges() -> Value {
    Value::List(STYLE_HEDGES.iter().map(|h| Value::Text((*h).into())).collect())
}

/// The Owner holds every verb. A member or a delegate (an agent in the place) seals its own try and reads cards; an
/// admin (a project's lead) reads and settles; a steward runs the review and the draw, completes checks and asks
/// for drafts.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER, STEWARD};
    let reads = [verbs::CARDS, verbs::CARD_GET, verbs::FINDINGS];
    let agent: Vec<Name> = [verbs::SEAL_CONFESS, verbs::CARDS, verbs::CARD_GET].to_vec();
    vec![
        RolePreset { role: MEMBER, powers: agent.clone() },
        RolePreset { role: DELEGATE, powers: agent },
        RolePreset { role: ADMIN, powers: reads.iter().cloned().chain([verbs::CARD_SETTLE]).collect() },
        RolePreset {
            role: STEWARD,
            powers: reads.iter().cloned().chain([verbs::REVIEW, verbs::SEAL_DRAW, verbs::CHECK_COMPLETE, verbs::CARD_ASK, verbs::STYLE]).collect(),
        },
    ]
}
