//! The declaration of the timers pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{DISPATCH_WAKE, EFFECT_ROWS, PACK, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::grant::roles::{ADMIN, DELEGATE, MEMBER};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version,
    Words,
};

pub const VERSION: Version = Version::new(0, 2, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.files = vec![FileDecl::of("PACK.md", include_bytes!("../PACK.md"))];
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl {
        name: EFFECT_ROWS,
        guarded: false,
    }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // One arming for one occurrence, at the place of its timer. It keeps the core's rule for a late job, which is to
    // run once (`Late::Run`), and a firing that failed is taken again: a timer is lost by no refusal.
    d.jobs = vec![
        JobDecl::new(verbs::FIRE, When::PerArming)
            .at_its_subject()
            .under_power(verbs::FIRE)
            .may_be_taken_again(),
        JobDecl::new(verbs::FIRE_WATCH, When::PerArming)
            .at_its_subject()
            .under_power(verbs::FIRE)
            .may_be_taken_again()
            .runs_armers_program(),
    ];
    d.words = Words {
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
        ..Words::default()
    };
    // What a firing needs of the pack's own Grant: itself, the read that shows it its timer, and the wake.
    d.grant_asked = GrantAsked {
        powers: [verbs::FIRE, powers::READ, DISPATCH_WAKE]
            .into_iter()
            .collect(),
    };
    d
}

/// A timer is an entity with its words; the two tables beside it are keyed under it and go with its erase. The pack
/// alone reads them, and every read of them goes through the timer, which the act's view narrows.
fn declared_kinds() -> Vec<KindDecl> {
    let mut timer = KindDecl::new(kinds::TIMER, TABLE_ENTITY, Shape::Entity { document: None });
    timer.erased_with = vec![
        kinds::PLAN,
        kinds::OCCURRENCE,
        kinds::WATCH,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let own = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    vec![
        timer.both_stand(),
        own(kinds::PLAN).both_stand(),
        own(kinds::OCCURRENCE),
        own(kinds::WATCH),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[EFFECT_ROWS])
    };
    let undone_by = |verb| Undo::ByVerb { verb };
    vec![
        write(
            verbs::ARM,
            form::ARM_ARGS,
            form::TIMER_SET,
            undone_by(verbs::DISARM),
        ),
        write(
            verbs::ARM_WATCH,
            form::ARM_WATCH_ARGS,
            form::TIMER_SET,
            undone_by(verbs::DISARM),
        ),
        write(
            verbs::CHANGE,
            form::CHANGE_ARGS,
            form::TIMER_SET,
            undone_by(verbs::CHANGE),
        ),
        write(
            verbs::PAUSE,
            form::TIMER_REF,
            form::TIMER_SET,
            undone_by(verbs::RESUME),
        ),
        write(
            verbs::RESUME,
            form::TIMER_REF,
            form::TIMER_SET,
            undone_by(verbs::PAUSE),
        ),
        write(
            verbs::DISARM,
            form::TIMER_REF,
            form::TIMER_SET,
            undone_by(verbs::RESUME),
        ),
        VerbDecl::read(verbs::READ, form::TIMER_REF, form::TIMER_SEEN),
        VerbDecl::read(verbs::LIST, form::NOTHING, form::TIMER_LIST),
        write(verbs::FIRE, form::OCCURRENCE, form::NOTHING, Undo::Unstated),
        VerbDecl {
            power: verbs::FIRE,
            ..write(
                verbs::FIRE_WATCH,
                form::OCCURRENCE,
                form::NOTHING,
                Undo::Unstated,
            )
        },
    ]
}

/// A place may bound its timers. Neither bound is set by default, and the vault's and a project's meet at the stricter.
fn declared_keys() -> Vec<KeyDecl> {
    let unset = |name, strictest, rule| {
        KeyDecl::new(name, Value::Absent, Value::Int(strictest), rule)
            .absent(AbsentEnd::Loosest, ValueType::Int)
            .at(&[PlaceKind::Vault, PlaceKind::Project])
    };
    vec![
        unset(keys::COUNT_MAX, 0, CompareRule::SmallerIsStricter),
        unset(keys::PERIOD_MIN_MS, i64::MAX, CompareRule::LargerIsStricter),
    ]
}

/// Whoever works at a place may keep timers there, a resident by its role as a person by theirs.
fn role_presets() -> Vec<RolePreset> {
    let powers = [
        verbs::ARM,
        verbs::ARM_WATCH,
        verbs::CHANGE,
        verbs::PAUSE,
        verbs::RESUME,
        verbs::DISARM,
        verbs::READ,
        verbs::LIST,
    ];
    [ADMIN, MEMBER, DELEGATE]
        .into_iter()
        .map(|role| RolePreset {
            role,
            powers: powers.to_vec(),
        })
        .collect()
}
