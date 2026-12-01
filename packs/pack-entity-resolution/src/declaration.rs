//! The declaration of the resolve pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_LINK_ROWS, HEARD_OBSERVATION, PACK, TAG_READ, keys, kinds, verbs, words};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::{MEMBER, STEWARD};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The cadence of the late pass: one day.
pub const DAY_MS: u64 = 86_400_000;
/// Today's `dreamer.identity.scan_turns`.
pub const RECHECK_TURNS_PER_RUN: i64 = 2048;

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
        JobDecl::hearing(verbs::HEAR).under_power(powers::WORK),
        JobDecl::new(verbs::RECHECK, When::Setting(keys::RECHECK_EVERY)).on_the_home_machine().may_be_taken_again(),
    ];
    d.words = Words { purposes: Vec::new(), receipt_words: Vec::new(), error_words: words::ALL.to_vec(), role_presets: role_presets() };
    // The Grant it asks for itself: the power its entry that hears runs under (as the examples: Memory's write), the
    // read that shows it entities, the tagger's read, and the late pass. Memory's restore of an archived entity is not
    // asked: the lookup cannot find an archived entity until need G11 is built.
    d.grant_asked.powers = [powers::WORK, powers::READ, TAG_READ, verbs::RECHECK].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("files/role_words.txt", ROLE_WORDS)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // A link is ids and offsets. It names its observation and the entities it binds as sources, so an erase of any of
    // them takes it. NO reader rule: a plain row under a rule is not given to the pack's own act (need ENTRES-N1), and
    // the entry that hears must see the links and provisional rows it wrote. So the table is given to this pack's
    // body alone, and every verb cuts to the call's place and serves an entity only to a reader who reads it.
    let link = KindDecl::new(kinds::LINK, kinds::LINK, Shape::Table).stays_on_one_machine(STAYS);
    // A provisional row holds the mention's words: it names its observation as its source, so the erase of the turn
    // (which takes the observation) takes it. No verb gives its words.
    let provisional = KindDecl::new(kinds::PROVISIONAL, kinds::PROVISIONAL, Shape::Table).stays_on_one_machine(STAYS);
    // The entity a "someone new" answer puts: its label is indexed by words, so the key finds it after.
    let mut someone = KindDecl::new(kinds::SOMEONE, TABLE_ENTITY, Shape::Entity { document: None });
    someone.indexed = Indexed { words: true, vector: false, graph: false };
    someone.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![link, provisional, someone]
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
    // One day from the install. "At night" needs a zone the vault's zone rules know; none is the vault's own here.
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    // Declared when code reads them (NOTES.md): `resolve.rungs`, `resolve.vector.margin` (50 thousandths) with the
    // vector rung (need ENTRES-N2), `resolve.recheck.open_asks` (64) and `resolve.recheck.retry` (3600 s) with the
    // questions of the late pass (need G9).
    vec![
        KeyDecl::new(keys::RECHECK_EVERY, daily.clone(), daily, CompareRule::NotComparable)
            .on_change(ChangeHook { jobs_armed_again: vec![verbs::RECHECK], waits_cleared: Vec::new() }),
        KeyDecl::new(keys::RECHECK_TURNS_PER_RUN, Value::Int(RECHECK_TURNS_PER_RUN), Value::Int(1), CompareRule::SmallerIsStricter),
    ]
}

fn role_presets() -> Vec<RolePreset> {
    let member = [verbs::READ, verbs::NEED, verbs::SETTLE, verbs::UNSETTLE];
    vec![
        RolePreset { role: MEMBER, powers: member.to_vec() },
        RolePreset { role: STEWARD, powers: member.into_iter().chain([verbs::RECHECK]).collect() },
    ]
}
