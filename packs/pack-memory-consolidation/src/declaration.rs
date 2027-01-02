//! The declaration of the pack `consolidate` (REWRITE of the old `dreamer_consolidation/mod.rs` and
//! `setting_keys.rs`: the old host's wiring is gone; a round is a verb, the upkeep a declared job, every number a
//! Setting). Data only.

use crate::forms::names as form;
use crate::{EFFECT_BELIEF, EFFECT_STRENGTH_ROWS, JOB_UPKEEP, PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, SettlementBookkeeping, Shape};
use core_pack_api::{
    BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, SettlementDecl,
    Undo, VerbDecl, Version, Words,
};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 4, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's numbers, each the default of its key (the brief's section 2; the old numbers where the old tree holds
/// them: `OBSERVED_*` from the old `claim/observed_preference.rs`, the cohort floor from `memory/claim_cluster.rs`).
pub mod defaults {
    pub const COHORT_FLOOR: i64 = 820;
    pub const MIN_SOURCES: i64 = 1;
    pub const SOAK_MS: i64 = 0;
    /// `consolidate.strength.w`, in thousandths: type 0.7; frequency, recency and variety 0.1 each.
    pub const STRENGTH_W: [(&str, i64); 4] = [("type", 700), ("frequency", 100), ("recency", 100), ("variety", 100)];
    pub const STANCE_OPPOSE: i64 = 500;
    pub const ARCHIVE_BELOW: i64 = 400;
    /// Thirty days.
    pub const ARCHIVE_QUIET_MS: i64 = 2_592_000_000;
    pub const OBSERVED_MIN_OBSERVATIONS: i64 = 3;
    pub const OBSERVED_MIN_SESSIONS: i64 = 2;
    pub const FANOUT_CLEAN: i64 = 8;
    pub const FANOUT_TAINTED: i64 = 1;
    pub const MAY_LIFT_RESTRICTION: bool = false;
    /// One hour.
    pub const UPKEEP_EVERY_MS: u64 = 3_600_000;
}

/// The core's kind of a claim: the kind of the claims this pack counts, archives and restores.
pub const CLAIM_KIND: Name = Name::new("memory.claim");

/// Why a strength row and the cursor do not travel.
pub const COUNTED_HERE: &str = "counted by the home machine's job from the claims and sources that machine holds";

/// The kinds. The two markers are claims of Memory's, written from their members: only a reader of every member
/// reads a marker, and an erase of a member takes it. A strength row and a round are read by the readers of their
/// sources and go with an erase of any of them (their lineage names the claim and every source counted).
pub fn declared_kinds() -> Vec<KindDecl> {
    let marker = |name: Name, role| KindDecl {
        settlement_bookkeeping: Some(role),
        erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK],
        indexed: Indexed { graph: true, ..Indexed::default() },
        ..KindDecl::new(name, TABLE_CLAIM, Shape::Claim)
    };
    let derived = |name: Name, table: Name| KindDecl { erased_with: vec![KIND_LINEAGE], ..KindDecl::new(name, table, Shape::Table) }.read_by(ReaderRule::ReadersOfSources);
    vec![
        derived(kinds::ROUND, kinds::TABLE_ROUND),
        marker(kinds::CONFLICT_OPEN, SettlementBookkeeping::ConflictOpen),
        marker(
            kinds::CONFLICT_RESOLVED,
            SettlementBookkeeping::ConflictResolved {
                open_kind: kinds::CONFLICT_OPEN,
            },
        )
        .both_stand(),
        derived(kinds::STRENGTH, kinds::TABLE_STRENGTH).stays_on_one_machine(COUNTED_HERE),
        // When the upkeep cursor holds the last claim's key, a derived write binds that claim as its source.
        // Without a key or if Memory refuses the derived write, the job writes the cursor without a source.
        // `consolidate.health` reports the refusal count, first refusal word and markers owed, not the raw row.
        KindDecl::new(kinds::CURSOR, kinds::TABLE_CURSOR, Shape::Table).stays_on_one_machine(COUNTED_HERE),
        // The mark of a restore lives until the next run of the upkeep, which folds it into the strength row or
        // drops it. A moment only, keyed under its claim's key: it goes with the claim's erase or delete.
        KindDecl::new(kinds::RESTORED, kinds::TABLE_RESTORED, Shape::Table).stays_on_one_machine(COUNTED_HERE).goes_with(&[CLAIM_KIND]),
    ]
}

/// The verbs, with the classes and undos of the brief's section 2.
pub fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[EFFECT_BELIEF]);
    let undone_by = |verb: Name| Undo::ByVerb { verb };
    vec![
        VerbDecl::read(verbs::COHORTS, form::COHORTS_ASKED, form::COHORTS_FOUND),
        // No loss is declared on the two verbs that may ask for a verdict: the money of a bought model leaves
        // through the nested model verb, which declares that loss and holds it on the caller's line itself.
        write(verbs::SETTLE, form::SETTLE_ASKED, form::SETTLED, undone_by(verbs::REVERT)),
        // The undo of a revert is the round's verb, called again: no verb is named.
        write(verbs::REVERT, form::REVERT_ASKED, form::REVERTED, Undo::Unstated),
        VerbDecl::read(verbs::CONFLICT_PAGE, form::CONFLICT_PAGE_ASKED, form::CONFLICT_PAGE),
        write(verbs::CONFLICT_SETTLE, form::CONFLICT_SETTLE_ASKED, form::CONFLICT_SETTLED, undone_by(verbs::REVERT)),
        write(verbs::DEMOTE, form::DEMOTE_ASKED, form::DEMOTED, undone_by(verbs::REVERT)),
        write(verbs::ARCHIVE, form::CLAIM_NAMED, form::ARCHIVE_DONE, undone_by(verbs::RESTORE)),
        write(verbs::RESTORE, form::CLAIM_NAMED, form::ARCHIVE_DONE, undone_by(verbs::ARCHIVE)),
        VerbDecl::read(verbs::STRENGTH_PAGE, form::STRENGTH_PAGE_ASKED, form::STRENGTH_PAGE),
        VerbDecl::read(verbs::HEALTH, form::NOTHING, form::HEALTH),
        // The job's verb: its rows are counted again from the claims by the next run, so no verb takes it back.
        VerbDecl::write(verbs::UPKEEP, form::NOTHING, form::UPKEEP_RUN, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_STRENGTH_ROWS, EFFECT_BELIEF]),
        // The entry that hears (line 37 of the second reading; G2's `JobDecl::hearing`): the same pass, woken by a
        // committed claim or edge; only the core calls it, never held. A feed and a cadence on ONE entry have no
        // declaration form, so the cadence stays on `consolidate.upkeep` and both share the job's one cursor.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::UPKEEP_HEARD, form::HEARD, form::UPKEEP_RUN, STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_STRENGTH_ROWS, EFFECT_BELIEF]) },
    ]
}

/// The Setting keys: every number the old code held as a constant, today's value its default. Two are RISKY (the
/// brief's ruling (a)): who can reach his accounts, and outside text steering an agent.
pub fn declared_keys() -> Vec<KeyDecl> {
    let vault = [PlaceKind::Vault];
    let smaller = |name: Name, default: i64, strictest: i64| KeyDecl::new(name, Value::Int(default), Value::Int(strictest), CompareRule::SmallerIsStricter).at(&vault);
    let larger = |name: Name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(i64::MAX), CompareRule::LargerIsStricter).at(&vault);
    let plain = |name: Name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(default), CompareRule::NotComparable).at(&vault);
    let predicates = |name| {
        let empty = Value::Text(String::new());
        KeyDecl::new(name, empty.clone(), empty, CompareRule::NotComparable).at(&vault)
    };
    let weights = Value::Map(defaults::STRENGTH_W.iter().map(|(k, v)| ((*k).to_string(), Value::Int(*v))).collect());
    let hourly = Trigger::Every { period_ms: defaults::UPKEEP_EVERY_MS, first: None }.to_value();
    vec![
        plain(keys::COHORT_FLOOR, defaults::COHORT_FLOOR),
        predicates(keys::SINGLE_VALUED_PREDICATES),
        predicates(keys::NORMALIZED_TEXT_PREDICATES),
        predicates(keys::ACCESS_RESTRICTING_PREDICATES),
        larger(keys::MIN_SOURCES, defaults::MIN_SOURCES),
        larger(keys::SOAK_MS, defaults::SOAK_MS),
        KeyDecl::new(keys::STRENGTH_W, weights.clone(), weights, CompareRule::NotComparable).at(&vault),
        plain(keys::STANCE_OPPOSE, defaults::STANCE_OPPOSE),
        smaller(keys::ARCHIVE_BELOW, defaults::ARCHIVE_BELOW, 0),
        larger(keys::ARCHIVE_QUIET_MS, defaults::ARCHIVE_QUIET_MS),
        larger(keys::OBSERVED_MIN_OBSERVATIONS, defaults::OBSERVED_MIN_OBSERVATIONS),
        larger(keys::OBSERVED_MIN_SESSIONS, defaults::OBSERVED_MIN_SESSIONS),
        plain(keys::FANOUT_CLEAN, defaults::FANOUT_CLEAN),
        // Outside text steering an agent: content from tools, imports or unknown ancestry is worked serially.
        smaller(keys::FANOUT_TAINTED, defaults::FANOUT_TAINTED, 1).risky(),
        // Who can reach his accounts: whether a settlement may lift a restriction on someone's access.
        KeyDecl::new(keys::MAY_LIFT_RESTRICTION, Value::Bool(defaults::MAY_LIFT_RESTRICTION), Value::Bool(false), CompareRule::FalseIsStricter).at(&vault).risky(),
        KeyDecl::new(keys::UPKEEP_EVERY, hourly.clone(), hourly, CompareRule::NotComparable)
            .at(&vault)
            .on_change(ChangeHook { jobs_armed_again: vec![JOB_UPKEEP], waits_cleared: Vec::new() }),
    ]
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_BELIEF, guarded: false }, EffectDecl { name: EFFECT_STRENGTH_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.settlement = Some(SettlementDecl {
        round: kinds::ROUND,
        conflict_open: kinds::CONFLICT_OPEN,
        conflict_resolved: kinds::CONFLICT_RESOLVED,
        strength: kinds::STRENGTH,
        restored: kinds::RESTORED,
        access_restricting_predicates: keys::ACCESS_RESTRICTING_PREDICATES,
        conflict_may_lift_restriction: keys::MAY_LIFT_RESTRICTION,
        archive_quiet_ms: keys::ARCHIVE_QUIET_MS,
    });
    d.jobs = vec![JobDecl::new(JOB_UPKEEP, When::Setting(keys::UPKEEP_EVERY)).on_the_home_machine().may_be_taken_again(), JobDecl::hearing(verbs::UPKEEP_HEARD).under_power(verbs::UPKEEP_HEARD)];
    // Claims, Memory's kind. A claim's evidence edges are its sources, written in the batch that writes the claim (an
    // evidence move changes the stamp too), so hearing the claim hears its edges; `memory.edge` is an
    // entity's relationship, which the upkeep does not count.
    d.hears = vec![TABLE_CLAIM];
    let reads = [verbs::COHORTS, verbs::CONFLICT_PAGE, verbs::STRENGTH_PAGE, verbs::HEALTH];
    d.words = Words {
        purposes: crate::body::PURPOSES.iter().map(|p| Name::new(p.as_str())).collect(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        // The steward holds every verb (`// CHOICE[CONS-5]`: the round is in the Steward preset only); a member
        // holds the reads and the revert.
        role_presets: vec![
            RolePreset { role: roles::STEWARD, powers: d.verbs.iter().filter(|v| v.callers != Callers::CoreOnly).map(|v| v.name.clone()).collect() },
            RolePreset { role: roles::MEMBER, powers: reads.iter().cloned().chain([verbs::REVERT]).collect() },
        ],
    };
    // Both the pack and the caller must hold the powers of the nested Memory verbs, and of the one read of a name.
    let powers = [JOB_UPKEEP, verbs::UPKEEP_HEARD, powers::READ, powers::WORK, powers::ARCHIVE, crate::body::RESOLVE_BIND_NAME];
    d.grant_asked = GrantAsked { powers: powers.into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}
