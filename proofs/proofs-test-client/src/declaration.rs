//! The declaration must be usable on a machine without this body.

use crate::forms::names as form;
use crate::{
    EFFECT_DIGEST_ROWS, EFFECT_NOTE_ROWS, HOOK_ANNOTATE_LENGTH, JOB_DIGEST_COUNT, PACK,
    keys, kinds, verbs, words,
};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, HookAt, HookDecl, OutcomeKind, RolePreset, Undo,
    VerbDecl, VerbPattern, VerbSelector, Version,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{powers::READ, roles::{GUEST, MEMBER}};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, Shape};

pub const VERSION: Version = Version::new(0, 1, 0);
pub const DAY_MS: u64 = 86_400_000;
pub const DEFAULT_COUNT: i64 = 20;
// TRIAL[notes-6] With SmallerIsStricter, i64::MAX represents an unbounded cap.
pub const NO_CAP: i64 = i64::MAX;
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
pub const CLASS_REVERSIBLE_WORK: Name = core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // OPEN[S1-Q3] This build registers a compiled body.
    d.body = BodyForm::Compiled;
    // TRIAL[notes-1] A Memory record must name its table and the kinds erased with it.
    let mut note = KindDecl::new(kinds::NOTE, TABLE_RECORD, Shape::Record);
    note.indexed.words = true;
    note.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // TRIAL[notes-8] A plain digest table has no declared source or level.
    d.kinds = vec![note, KindDecl::new(kinds::DIGEST, kinds::TABLE_DIGEST, Shape::Table)];
    d.effects = [EFFECT_NOTE_ROWS, EFFECT_DIGEST_ROWS].into_iter()
        .map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[C12] The home machine counts once per vault and permits takeover on lease expiry.
    d.jobs = vec![JobDecl::new(JOB_DIGEST_COUNT, When::Setting(keys::DIGEST_EVERY))
        .on_the_home_machine().may_be_taken_again()];
    d.hooks = vec![HookDecl {
        name: HOOK_ANNOTATE_LENGTH,
        at: HookAt::After(VerbSelector { verbs: vec![VerbPattern::Exact(verbs::PUT)], keys: Vec::new() }),
        actors: Vec::new(),
        priority: 0,
        outcomes: vec![OutcomeKind::Annotate],
    }];
    let reads = vec![verbs::LIST, verbs::FIND, verbs::DIGEST_READ];
    let member = [verbs::PUT, verbs::ARCHIVE].into_iter().chain(reads.iter().cloned()).collect();
    d.words.role_presets = vec![
        RolePreset { role: MEMBER, powers: member },
        RolePreset { role: GUEST, powers: reads },
    ];
    d.words.error_words = words::ALL.to_vec();
    // TRIAL[notes-9] TRIAL[notes-20] The job needs its own name and Memory's read power.
    d.grant_asked.powers = [JOB_DIGEST_COUNT, READ].into_iter().collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_NOTE_ROWS];
    vec![
        VerbDecl::write(verbs::PUT, form::PUT_ARGS, form::PUT_OUTPUT, CLASS_REVERSIBLE_WORK,
            Undo::ByVerb { verb: verbs::ARCHIVE }, &fx),
        // TRIAL[notes-4] Memory's restore is not a declared verb of this pack.
        VerbDecl::write(verbs::ARCHIVE, form::ARCHIVE_ARGS, form::ARCHIVE_OUTPUT,
            CLASS_REVERSIBLE_WORK, Undo::Unstated, &fx),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::NOTES),
        VerbDecl::read(verbs::FIND, form::FIND_ARGS, form::FOUND),
        VerbDecl::read(verbs::DIGEST_READ, form::DIGEST_ARGS, form::DIGESTS),
        // TRIAL[notes-18] Gate dispatches a job by its matching verb.
        VerbDecl::write(JOB_DIGEST_COUNT, form::COUNT_ARGS, form::COUNTED,
            CLASS_REVERSIBLE_WORK, Undo::Unstated, &[EFFECT_DIGEST_ROWS]),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let numeric = |name, value, rule| {
        KeyDecl::new(name, Value::Int(value), Value::Int(value), rule)
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person])
    };
    let daily = Trigger::Every { period_ms: DAY_MS, first: None }.to_value();
    vec![
        // TRIAL[notes-5] A preference has no ordering of stricter values.
        numeric(keys::DEFAULT_COUNT, DEFAULT_COUNT, CompareRule::NotComparable),
        // CHOICE[C21] The default refuses no work, so the cap needs no carrier.
        numeric(keys::MAX_BYTES, NO_CAP, CompareRule::SmallerIsStricter),
        KeyDecl::new(keys::DIGEST_EVERY, daily.clone(), daily, CompareRule::NotComparable)
            .on_change(ChangeHook { jobs_armed_again: vec![JOB_DIGEST_COUNT], waits_cleared: Vec::new() }),
    ]
}
