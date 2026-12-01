//! Need G4, the install's side: what a declaration may say of a kind of work and its entry.

use crate::{validate, words};
use core_base::register::Name;
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, Undo, VerbDecl, Version, WorkDecl};

fn n(s: &'static str) -> Name {
    Name::new(s)
}

fn entry(class: &'static str) -> VerbDecl {
    VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(n("mill.grind"), n("mill.form"), n("mill.form"), n(class), Undo::Unstated, &[n("mill.keep")]) }
}

fn mill(entry: Option<VerbDecl>) -> Declaration {
    let mut d = Declaration::new(n("mill"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: n("mill.keep"), guarded: false }];
    d.verbs = entry.into_iter().collect();
    d.work = vec![WorkDecl::new(n("mill.grind")).may_be_taken_again(&[n("mill.jammed")])];
    d
}

/// The entry of a kind of work is the verb of the kind's name, only the core calls it, and it writes under the
/// class of an entry only the core calls: so no caller's input reaches it. A kind is declared once, and its
/// declaration is part of the pack's canonical bytes.
#[test]
fn g4_a_kind_of_work_has_one_entry_only_the_core_calls() {
    let class = "checkin.class.standing_grant_work";
    validate(&mill(Some(entry(class)))).expect("a kind of work and its entry");
    let word = |decl: &Declaration| validate(decl).expect_err("the install refuses it").word;
    assert_eq!(word(&mill(None)), words::WORK_ENTRY, "no verb of the kind's name");
    assert_eq!(word(&mill(Some(VerbDecl { callers: Callers::HoldersOfPower, ..entry("checkin.class.reversible_work") }))), words::WORK_ENTRY, "an entry others may call");
    assert_eq!(word(&mill(Some(entry("checkin.class.reversible_work")))), words::WORK_ENTRY, "an entry of another class");
    let mut twice = mill(Some(entry(class)));
    twice.work.push(WorkDecl::new(n("mill.grind")));
    assert_eq!(word(&twice), words::DECLARED_TWICE);
    // The kind is in the declaration's one form: read back, and a pack that declares none has the bytes it had.
    let declared = mill(Some(entry(class)));
    assert_eq!(Declaration::decode(&declared.encode()).expect("the canonical bytes read back").work, declared.work);
    let plain = Declaration::new(n("mill"), Version::new(1, 0, 0)).encode();
    assert!(!plain.windows(4).any(|w| w == b"work"), "a declaration with no kind of work does not name the field");
}
