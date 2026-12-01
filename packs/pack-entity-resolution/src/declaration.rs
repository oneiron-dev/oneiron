//! The declaration of the resolve pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_LINK_ROWS, HEARD_OBSERVATION, PACK, TAG_READ, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::{MEMBER, STEWARD};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Memory's verb that brings an archived entity back (a nested call of this pack's lookup; need NEW of the brief).
pub const MEMORY_RESTORE: Name = Name::new("memory.restore");
/// Memory's verb that puts one entity (the settle of "someone new"; a move of `MemoryCalls` as built).
pub const MEMORY_PUT_ENTITY: Name = Name::new("memory.put_entity");

/// The rungs, in the old linker's order (`T/save.rs`, `Linker::link`): the key, the hints, the sounds, the roles,
/// and the vector that orders what is left.
pub const RUNGS_IN_ORDER: [Name; 5] =
    [Name::new("resolve.rung.exact_key"), Name::new("resolve.rung.hint"), Name::new("resolve.rung.sounds_like"), Name::new("resolve.rung.role"), Name::new("resolve.rung.vector")];

/// Today's `linker.vector.margin` (`T/vector.rs` line 27), 0.05, in thousandths.
pub const VECTOR_MARGIN_MILLI: i64 = 50;
/// Today's `dreamer.identity.scan_turns`.
pub const RECHECK_TURNS_PER_RUN: i64 = 2048;
/// Today's `dreamer.identity.max_open_asks`.
pub const RECHECK_OPEN_ASKS: i64 = 64;
/// Today's `dreamer.identity.retry_secs`.
pub const RECHECK_RETRY_SECS: i64 = 3600;

/// The text for models.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The words of role and kinship, for each language (old `T/role.rs` lines 47 to 64).
pub const ROLE_WORDS: &[u8] = include_bytes!("../files/role_words.txt");

const STAYS: &str = "made from the tagger's observation, which stays on the machine that made it";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_LINK_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hears = vec![HEARD_OBSERVATION];
    d.jobs = vec![
        JobDecl::hearing(verbs::HEAR).under_power(verbs::HEAR),
        JobDecl::new(verbs::RECHECK, When::Setting(keys::RECHECK_EVERY)).on_the_home_machine().may_be_taken_again(),
    ];
    d.words = Words { purposes: Vec::new(), receipt_words: Vec::new(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // The Grant it asks for itself: its two entries, the read that shows it entities and observations, the tagger's
    // read, and Memory's two verbs it calls nested.
    d.grant_asked.powers = [verbs::HEAR, verbs::RECHECK, verbs::SETTLE, powers::READ, TAG_READ, MEMORY_RESTORE, MEMORY_PUT_ENTITY].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("files/role_words.txt", ROLE_WORDS)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A link is ids and offsets. It names its observation and the entities it binds as sources, so it is read only by
    // whoever reads them all, and an erase of any of them takes it.
    let link = KindDecl::new(kinds::LINK, kinds::LINK, Shape::Table).read_by(ReaderRule::ReadersOfSources).stays_on_one_machine(STAYS);
    // A provisional row holds the mention's words: it names its observation as its source, so the erase of the turn
    // (which takes the observation) takes it.
    let provisional = KindDecl::new(kinds::PROVISIONAL, kinds::PROVISIONAL, Shape::Table).read_by(ReaderRule::ReadersOfSources).stays_on_one_machine(STAYS);
    // A hint is words of context: a record of Memory's made from the answer's turn.
    let mut hint = KindDecl::new(kinds::HINT, TABLE_RECORD, Shape::Record).stays_on_one_machine(STAYS);
    hint.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // The entity a "someone new" answer puts: its label is indexed by words, so the key finds it after.
    let mut someone = KindDecl::new(kinds::SOMEONE, TABLE_ENTITY, Shape::Entity { document: None });
    someone.indexed = Indexed { words: true, vector: false, graph: false };
    someone.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![link, provisional, hint, someone]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_LINK_ROWS];
    let hear = VerbDecl::write(verbs::HEAR, form::HEAR_ARGS, form::HEAR_OUTPUT, STANDING_GRANT_WORK, Undo::Unstated, &fx);
    vec![
        VerbDecl::read(verbs::READ, form::READ_ARGS, form::READ_OUTPUT),
        // A question put to a person is not taken back: the brief declares it one-way.
        VerbDecl::write(verbs::NEED, form::NEED_ARGS, form::NEED_OUTPUT, REVERSIBLE_WORK, Undo::OneWay, &fx),
        VerbDecl::write(verbs::SETTLE, form::SETTLE_ARGS, form::SETTLE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::UNSETTLE }, &fx),
        VerbDecl::write(verbs::UNSETTLE, form::UNSETTLE_ARGS, form::UNSETTLE_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::SETTLE }, &fx),
        VerbDecl::write(verbs::RECHECK, form::RECHECK_ARGS, form::RECHECK_OUTPUT, REVERSIBLE_WORK, Undo::ByVerb { verb: verbs::UNSETTLE }, &fx),
        VerbDecl { callers: Callers::CoreOnly, ..hear },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let rungs = Value::List(RUNGS_IN_ORDER.iter().cloned().map(Value::Name).collect());
    let nightly = Trigger::Civil { hour: 3, minute: 0, zone: "UTC".into(), days: Vec::new() }.to_value();
    vec![
        // The order counts: no list is stricter than another.
        KeyDecl::new(keys::RUNGS, rungs.clone(), rungs, CompareRule::NotComparable),
        // It removes no candidate: a larger margin puts nobody first more often, which refuses nothing.
        KeyDecl::new(keys::VECTOR_MARGIN, Value::Int(VECTOR_MARGIN_MILLI), Value::Int(VECTOR_MARGIN_MILLI), CompareRule::NotComparable),
        KeyDecl::new(keys::RECHECK_EVERY, nightly.clone(), nightly, CompareRule::NotComparable)
            .on_change(ChangeHook { jobs_armed_again: vec![verbs::RECHECK], waits_cleared: Vec::new() }),
        KeyDecl::new(keys::RECHECK_TURNS_PER_RUN, Value::Int(RECHECK_TURNS_PER_RUN), Value::Int(1), CompareRule::SmallerIsStricter),
        KeyDecl::new(keys::RECHECK_OPEN_ASKS, Value::Int(RECHECK_OPEN_ASKS), Value::Int(1), CompareRule::SmallerIsStricter),
        KeyDecl::new(keys::RECHECK_RETRY, Value::Int(RECHECK_RETRY_SECS), Value::Int(86_400), CompareRule::LargerIsStricter),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let member = [verbs::READ, verbs::NEED, verbs::SETTLE, verbs::UNSETTLE];
    vec![
        RolePreset { role: MEMBER, powers: member.to_vec() },
        RolePreset { role: STEWARD, powers: member.into_iter().chain([verbs::RECHECK]).collect() },
    ]
}
