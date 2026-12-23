//! The declaration of the tag pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_OBSERVATION_ROWS, PACK, keys, kinds, theirs, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{Backoff, JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, PlaceFrom, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The form of the tag slot's request and answer, for whoever serves the slot.
pub const TAG_SLOT_TEXT: &[u8] = include_bytes!("../TAG-SLOT.md");

/// The defaults of the keys: today's numbers, read from the old code (`tagging/input.rs`, `tagging/register.rs`,
/// `tagging/output.rs`, `tagging/reconciler/older_sets.rs`) and from the design's table of keys.
pub mod defaults {
    pub const CONTEXT: i64 = 256;
    pub const CONTEXT_MESSAGES_PER_TURN: i64 = 256;
    pub const AGAIN_AFTER: i64 = 2;
    pub const REMARK_TURNS_PER_RUN: i64 = 256;
    pub const DAY_MS: u64 = 86_400_000;
    /// The wait after one turn's failed try: first 5 s, doubling, at most 300 s.
    pub const RETRY_FIRST_MS: u64 = 5_000;
    pub const RETRY_CAP_MS: u64 = 300_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_OBSERVATION_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        // The entry that hears a turn: the core arms it when a heard kind has changes this pack was not told.
        JobDecl::hearing(verbs::MARK).under_power(verbs::MARK),
        // Armed for one turn, fired at the turn's place. A failed try is tried again after the back-off.
        JobDecl::new(verbs::PAY, When::PerArming)
            .at_its_subject()
            .under_power(verbs::PAY)
            .may_be_taken_again()
            .with_backoff(Backoff { first_ms: defaults::RETRY_FIRST_MS, cap_ms: Some(defaults::RETRY_CAP_MS) }),
        // Each machine makes its own observations, so each machine looks for what is missing or old on it.
        JobDecl::new(verbs::REMARK, When::Setting(keys::REMARK_EVERY)).under_power(verbs::REMARK).may_be_taken_again(),
    ];
    d.hears = vec![theirs::TURN, theirs::MESSAGE, theirs::KEPT_TURN, theirs::KEPT_MESSAGE];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: words::RECEIPTS.to_vec(),
        error_words: words::ERRORS.to_vec(),
        role_presets: vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::READ, verbs::STATUS, verbs::TURN, verbs::FORGET] }],
    };
    // The Grant the pack asks for itself: its three entries, the read that shows it the talk, the tag slot, and
    // the verbs the serving pack calls inside `model.tag`.
    d.grant_asked.powers = [verbs::MARK, verbs::PAY, verbs::REMARK, powers::READ, theirs::MODEL_TAG, theirs::MODEL_OFFERS].into_iter().chain(theirs::MODEL_INSIDE_TAG).collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("TAG-SLOT.md", TAG_SLOT_TEXT)];
    d
}

/// [`declaration`] for a build whose pack `talk` is the keeper of the core's turns. That `talk` declares neither of
/// the two older kinds, and the core takes no build in which a pack hears a kind of another pack of the build that
/// nobody declares (`pack.unknown_reference`): there the two older names are left out. All else is the same.
pub fn declaration_beside_keeper() -> Declaration {
    let mut d = declaration();
    d.hears.retain(|kind| ![theirs::TURN, theirs::MESSAGE].contains(kind));
    d
}

/// The kind others hear is a derived Record of Memory's: it is read by whoever reads every source it was written
/// from (the turn, the talk the tagger was shown) and goes with an erase of any of them. The three plain tables of
/// the pack's own (which observation is current, what a firing is on its way for, what the pack's own job passes
/// over) name their turn as their source.
fn declared_kinds() -> Vec<KindDecl> {
    let mut observation = KindDecl::new(kinds::OBSERVATION, TABLE_RECORD, Shape::Record).stays_on_one_machine("derived: every machine with a tagger makes its own");
    observation.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    vec![
        observation,
        table(kinds::CURRENT).stays_on_one_machine("it names an observation, which stays"),
        table(kinds::ARMED).stays_on_one_machine("an arming is its machine's own"),
        table(kinds::PASSED_OVER).stays_on_one_machine("it says what this machine read or was told to forget"),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_OBSERVATION_ROWS];
    let by_forget = || Undo::ByVerb { verb: verbs::FORGET };
    vec![
        // The two reads act at the place the call's frame names, which the Gate judges: a pack that hears an
        // observation at the vault's level asks at the place of the row it was told of.
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_OUTPUT) },
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(verbs::STATUS, form::STATUS_ARGS, form::STATUS_OUTPUT) },
        // The entry that hears: only the core calls it, never held.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::MARK, form::HEARD, form::MARKED, STANDING_GRANT_WORK, Undo::Unstated, &fx) },
        VerbDecl::write(verbs::PAY, form::ARMED_ABOUT, form::TURN_OUTPUT, REVERSIBLE_WORK, by_forget(), &fx),
        // One run arms many turns; `tag.forget` takes back one of them, so no one verb undoes a run.
        VerbDecl::write(verbs::REMARK, form::NOTHING, form::MARKED, REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::write(verbs::TURN, form::TURN_ARGS, form::TURN_OUTPUT, REVERSIBLE_WORK, by_forget(), &fx),
        VerbDecl::write(verbs::FORGET, form::FORGET_ARGS, form::FORGET_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::TURN }, &fx),
    ]
}

/// The Setting keys. Every one is NORMAL: none stands before one of the four losses.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |key, default: i64| KeyDecl::new(key, Value::Int(default), Value::Int(default), CompareRule::NotComparable);
    let map = |key, default: Value| KeyDecl::new(key, default.clone(), default, CompareRule::NotComparable);
    let arms_remark = || ChangeHook { jobs_armed_again: vec![verbs::REMARK], waits_cleared: Vec::new() };
    let daily = Trigger::Every { period_ms: defaults::DAY_MS, first: None }.to_value();
    vec![
        // Off: nothing is armed. The entry that hears and `tag.remark` run at the vault's level and read this value.
        KeyDecl::new(keys::ON, Value::Bool(true), Value::Bool(false), CompareRule::FalseIsStricter)
            .at(&[PlaceKind::Vault, PlaceKind::Machine])
            .on_change(arms_remark()),
        map(keys::LABELS, crate::forms::shipped_labels()),
        map(keys::RELATIONS, crate::forms::shipped_relations()),
        int(keys::CONTEXT, defaults::CONTEXT),
        int(keys::CONTEXT_MESSAGES_PER_TURN, defaults::CONTEXT_MESSAGES_PER_TURN),
        // Not set: a label of any length is kept (the old engine refused one over 64 bytes).
        KeyDecl::new(
            keys::LABEL_MAX_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        int(keys::AGAIN_AFTER, defaults::AGAIN_AFTER),
        KeyDecl::new(keys::REMARK_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(arms_remark()),
        int(keys::REMARK_TURNS_PER_RUN, defaults::REMARK_TURNS_PER_RUN),
    ]
}
