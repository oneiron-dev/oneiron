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

/// The promise (G194; companion-care 6.1, the key parts of coach 6.3 and dreamer 6.3): a build declaration with no
/// body brings its keys, each in force at its default with its mark, and keeps them across a close and a reopen;
/// a value the Owner sets is read back after the reopen. The pack has no verb: a call of its name is refused.
#[test]
fn a_bodyless_pack_of_the_build_brings_its_keys_at_their_defaults_and_marks() {
    let mut vault = vault();
    for (key, default, risky) in [
        (CARE_PROFILE_ON, Value::Bool(false), false),
        (COACH_ISSUES_EVERY, Value::Int(DAY_MS), false),
        (COACH_WHEN_EMPTY, Value::Name(Name::new("wait")), true),
        (DREAMER_WRAP_AFTER_MS, Value::Int(180_000), false),
    ] {
        let read = in_force(&mut vault, key.clone());
        assert_eq!(read.value, default, "{key} is in force at its default");
        assert_eq!(read.mark.map(|m| m.is_normal()), Some(!risky), "{key} carries its declared mark");
    }
    for (key, value) in [(DREAMER_WRAP_AFTER_MS, Value::Int(1)), (COACH_ISSUES_EVERY, Value::Int(2 * DAY_MS))] {
        let set = vault.set_signed(None, key, value);
        vault.done_or_confirmed(set, &SET);
    }
    vault.reopen();
    assert_eq!(in_force(&mut vault, DREAMER_WRAP_AFTER_MS).value, Value::Int(1), "the wrap time set to 1 holds after a reopen");
    assert_eq!(in_force(&mut vault, COACH_ISSUES_EVERY).value, Value::Int(2 * DAY_MS), "a cadence set holds after a reopen");
    assert_eq!(in_force(&mut vault, CARE_PROFILE_ON).value, Value::Bool(false), "a key nobody set keeps its default");
    let no_verb = vault.owner_answer(CARE_PROFILE, &(), core_vault::log::log_place());
    assert_eq!(refused(no_verb).word, core_gate::words::NO_SUCH_VERB, "the pack brought no verb");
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

/// The door (coach 6.6 and 6.9, the key parts; the owner's ruling on the one mark): a holder of the ordinary Grant
/// for Settings sets a NORMAL key of a bodyless pack, and the RISKY key of the same pack is refused to them with the
/// word that names the Owner; the Owner sets it.
#[test]
fn a_risky_key_of_a_bodyless_pack_is_refused_to_a_member_and_set_by_the_owner() {
    let mut vault = vault();
    let (member, _) = two_members_who_may_set(&mut vault);
    let cadence = vault.set_signed(Some(member.key), COACH_ISSUES_EVERY, Value::Int(2 * DAY_MS));
    assert!(matches!(&cadence, CallAnswer::Done { receipt, .. } if receipt.verb == SET), "a normal key lands with its receipt: {cadence:?}");
    assert_eq!(in_force(&mut vault, COACH_ISSUES_EVERY).value, Value::Int(2 * DAY_MS));
    let tried = vault.set_signed(Some(member.key), COACH_WHEN_EMPTY, Value::Name(Name::new("overdraw")));
    assert_eq!(refused(tried).word, core_setting::words::RISKY_NEEDS_OWNER);
    assert_eq!(in_force(&mut vault, COACH_WHEN_EMPTY).value, Value::Name(Name::new("wait")), "the member's try changed nothing");
    let set = vault.set_signed(None, COACH_WHEN_EMPTY, Value::Name(Name::new("local_model")));
    vault.done_or_confirmed(set, &SET);
    assert_eq!(in_force(&mut vault, COACH_WHEN_EMPTY).value, Value::Name(Name::new("local_model")));
}

/// The door (companion-care 6.4, the key part): of two members who hold the same Grant for Settings, the first
/// switches `care.profile.on` at their own place; neither the second nor the Owner can switch it at that place.
#[test]
fn a_person_switches_their_own_profile_key_and_another_member_cannot() {
    let mut vault = vault();
    let (first, second) = two_members_who_may_set(&mut vault);
    let own = SettingPlace::Person(first.person.0);
    let set_own = vault.set_signed_at(Some(first.key), CARE_PROFILE_ON, own, Value::Bool(true));
    assert!(matches!(set_own, CallAnswer::Done { .. }), "the person's own switch lands: {set_own:?}");
    let for_another = vault.set_signed_at(Some(second.key), CARE_PROFILE_ON, own, Value::Bool(false));
    assert_eq!(refused(for_another).word, core_gate::commit::words::OUTSIDE_THE_PLACE, "a slot at another person's place is outside the second's act");
    let by_the_owner = vault.set_signed_at(None, CARE_PROFILE_ON, own, Value::Bool(false));
    assert_eq!(refused(by_the_owner).word, core_gate::commit::words::OUTSIDE_THE_PLACE, "nor the Owner (companion-care, ruling (a))");
}

/// The door (DESIGN.md 3.8, "Keys arrive with a build"; `core_setting::check_pack_install`): a pack installed while
/// the vault runs, not compiled into its build, brings no new key: its install is refused with the word that says
/// so, and the key is not in force.
#[test]
fn a_pack_installed_while_the_vault_runs_brings_no_new_key() {
    let mut vault = Vault::open(Build::default());
    let tried = vault.owner_frame(core_pack::verbs::INSTALL, ActInput { args: care().encode(), ..ActInput::default() }, core_vault::log::log_place());
    assert_eq!(refused(tried).word, core_setting::words::NEW_KEY_WHILE_RUNNING);
    let _ = refused(vault.owner_answer(READ, &CARE_PROFILE_ON, core_vault::log::log_place()));
}

/// The door (the risk G194 names: a runtime pack defining risky policy): a later version of a bodyless pack
/// installed while the vault runs cannot move a key's mark. With `coach.line.when_empty` declared normal, its
/// install is refused and the key stays risky.
#[test]
fn a_pack_installed_while_the_vault_runs_cannot_move_a_keys_mark() {
    let mut vault = vault();
    let mut later = coach();
    later.version = Version::new(0, 2, 0);
    later.keys = later.keys.into_iter().map(|k| if k.name == COACH_WHEN_EMPTY { KeyDecl { set_by: Default::default(), ..k } } else { k }).collect();
    let tried = vault.owner_frame(core_pack::verbs::INSTALL, ActInput { args: later.encode(), ..ActInput::default() }, core_vault::log::log_place());
    assert_eq!(refused(tried).word, core_setting::words::DECLARATION_INVALID);
    assert_eq!(in_force(&mut vault, COACH_WHEN_EMPTY).mark.map(|m| m.is_normal()), Some(false), "the key stays risky");
}

/// The door (the risk G194 names: shadow keys): a bodyless pack of the build that declares a key under another
/// pack's name, here `coach.line.when_empty` declared normal by `care`, stops the build: the vault does not open.
#[test]
fn a_bodyless_pack_declares_no_key_under_another_packs_name() {
    let mut shadow = care();
    shadow.keys.push(KeyDecl::new(COACH_WHEN_EMPTY, Value::Name(Name::new("overdraw")), Value::Name(Name::new("overdraw")), CompareRule::NotComparable).at(&[PlaceKind::Vault]));
    let machine = Machine::new();
    let opening = proofs_host::Opening { compiled: vec![shadow, coach()], ..machine.opening() };
    let refusal = match proofs_host::Host::open(opening) {
        Ok(_) => panic!("a build with a shadow key opens"),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.word, core_pack::words::NOT_UNDER_OWN_NAME, "{refusal}");
}

