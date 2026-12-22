//! Need G194: a pack compiled into a build with NO body (`BodyForm::None`) brings its kinds and its Setting keys,
//! through the base host and the real Gate. The packs here are the key parts of three pack briefs as they declare
//! them: `care` (companion-care, a kind and the person's own switch), `coach` (a cadence and the risky
//! `coach.line.when_empty`) and `dreamer` (the wrap time). None of them has a verb, a job or a hook.
//!
//! The doors on the other side: a pack installed while the vault runs brings no new key and cannot move a key's
//! mark, and a pack of the build declares no key under another pack's name.

use core_gate::core_body::part_a::setting::{READ, SET, ValueInForce};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{ActInput, Declaration, Version};
use core_gate::types::CallAnswer;
use core_grant::Reach;
use core_pack_api::decls::grant::Holder;
use core_setting::SettingPlace;
use proofs_host::{Build, LetIn, Machine, Vault, refused};

const CARE: Name = Name::new("care");
const CARE_PROFILE: Name = Name::new("care.profile");
const CARE_PROFILE_ON: Name = Name::new("care.profile.on");
const COACH: Name = Name::new("coach");
const COACH_ISSUES_EVERY: Name = Name::new("coach.issues.every");
const COACH_WHEN_EMPTY: Name = Name::new("coach.line.when_empty");
const DREAMER: Name = Name::new("dreamer");
const DREAMER_WRAP_AFTER_MS: Name = Name::new("dreamer.wake.wrap_after_ms");

const DAY_MS: i64 = 86_400_000;

/// companion-care's declaration as its brief gives it, cut to one key: a kind and the person's own switch, off.
fn care() -> Declaration {
    let mut d = Declaration::new(CARE, Version::new(0, 1, 0));
    d.kinds = vec![KindDecl::new(CARE_PROFILE, CARE_PROFILE, Shape::Table)];
    d.keys = vec![KeyDecl::new(CARE_PROFILE_ON, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).at(&[PlaceKind::Vault, PlaceKind::Person])];
    d
}

/// coach's keys: one cadence (normal) and what a due wake does on an empty line (RISKY, `wait` by default).
fn coach() -> Declaration {
    let mut d = Declaration::new(COACH, Version::new(0, 1, 0));
    d.keys = vec![
        KeyDecl::new(COACH_ISSUES_EVERY, Value::Int(DAY_MS), Value::Int(DAY_MS), CompareRule::LargerIsStricter).at(&[PlaceKind::Vault]),
        KeyDecl::new(COACH_WHEN_EMPTY, Value::Name(Name::new("wait")), Value::Name(Name::new("wait")), CompareRule::NotComparable).at(&[PlaceKind::Vault]).risky(),
    ];
    d
}

/// dreamer's wrap time: after it a wake starts no new step.
fn dreamer() -> Declaration {
    let mut d = Declaration::new(DREAMER, Version::new(0, 1, 0));
    d.keys = vec![KeyDecl::new(DREAMER_WRAP_AFTER_MS, Value::Int(180_000), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault])];
    d
}

/// The three bodyless packs compiled in, and installed by the Owner.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_declaration(care()).with_declaration(coach()).with_declaration(dreamer()));
    for d in [care(), coach(), dreamer()] {
        vault.install(&d);
    }
    vault
}

fn in_force(vault: &mut Vault, key: Name) -> ValueInForce {
    vault.owner(READ, &key, core_vault::log::log_place())
}

/// Two members, each given the ordinary Grant for Settings (`setting.set`, reach the vault) by the Owner, and the
/// Owner's row that lets reversible work go unasked: the set-up of a person who may change Settings at all.
fn two_members_who_may_set(vault: &mut Vault) -> (LetIn, LetIn) {
    let (first, second) = (vault.let_in("a first member", None), vault.let_in("a second member", None));
    for person in [first.person, second.person] {
        vault.give(Holder::person(person), None, &[SET], Reach::Vault);
    }
    vault.never_ask_for_reversible_work();
    (first, second)
}

