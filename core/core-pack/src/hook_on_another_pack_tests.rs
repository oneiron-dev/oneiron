//! A hook on a verb of ANOTHER pack, at the build and at the install (the packs' needs of the two policy packs):
//! the verb's pack may be absent, and a hook before the verb asks the power to run before it.

use crate::hooks::{run_before, verb_run_before};
use crate::tests::{core, mail, notes, refused_with};
use crate::*;
use core_base::register::Name;

fn n(name: &'static str) -> Name {
    Name::new(name)
}

/// A pack of hooks only: one hook, at `at`, that may stop the act; and the powers it asks for itself.
fn judge(at: HookAt, asks: &[Name]) -> Declaration {
    let mut d = Declaration::new(n("judge"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks = vec![HookDecl { name: n("judge.rule"), at, actors: vec![], priority: 0, outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip] }];
    d.grant_asked.powers = asks.iter().cloned().collect();
    d
}

fn on(verb: &'static str) -> VerbSelector {
    VerbSelector { verbs: vec![VerbPattern::Exact(n(verb))], keys: vec![] }
}

/// The power's name is made from the verb's and read back; no other power reads as one; and a declaration that
/// asks for it names nothing the build does not know, whether or not the verb's pack is there.
#[test]
fn the_power_to_run_before_a_verb_is_named_by_the_verb_and_needs_no_declaration() {
    let send = n("mail.message.send");
    assert_eq!(run_before(&send).as_str(), "pack.run_before.mail.message.send");
    assert_eq!(verb_run_before(&run_before(&send)), Some(send.clone()));
    assert_eq!(verb_run_before(&send), None);
    let asks = judge(HookAt::Before(on("mail.message.send")), &[run_before(&send)]);
    put_together(&core(), &[asks.clone(), mail(Version::new(1, 0, 0))]).expect("with the verb's pack in the build");
    put_together(&core(), &[asks]).expect("and with no pack of that verb: the hook waits for it");
}

/// A hook that names exactly a verb of a pack that is not in the build builds and installs, and stands in the
/// table of hooks: it matches by the verb's name once that pack is there. A verb nobody declares under a pack that
/// IS here is still refused.
#[test]
fn a_hook_on_a_verb_of_a_pack_that_is_not_in_the_build_waits_for_that_pack() {
    let waits = judge(HookAt::Before(on("courier.send")), &[run_before(&n("courier.send"))]);
    let tables = put_together(&core(), &[waits.clone()]).expect("the build is not refused");
    assert!(tables.hooks_on(&n("courier.send"), Phase::Before).any(|hook| hook.decl.name == n("judge.rule")), "the hook is in the table, by the verb's name");
    assert_eq!(tables.waiting, vec![NameUsed { table: NameTable::Verb, name: n("courier.send"), by: n("judge.rule") }], "the build says which hook's verb waits");
    let alone = put_together(&core(), &[notes()]).expect("a build without the pack of hooks");
    let told = check_install(&alone, &waits).expect("and the install of the pack of hooks lands");
    assert_eq!(told, tables.waiting, "the install's answer names the same wait: the Owner is told");
    // A kind a pack hears, of a pack that is not there, is answered the same way.
    let mut hears = mail(Version::new(1, 0, 0));
    hears.hears.push(n("notes.note"));
    let told = put_together(&core(), &[hears]).expect("the hearing pack builds").waiting;
    assert!(told.contains(&NameUsed { table: NameTable::Kind, name: n("notes.note"), by: n("mail") }), "the heard kind waits for its pack: {told:?}");
    let misspelt = judge(HookAt::Before(on("notes.nothing")), &[run_before(&n("notes.nothing"))]);
    refused_with(put_together(&core(), &[misspelt, notes()]), words::UNKNOWN_REFERENCE);
}

/// A blocking hook before a verb of another pack asks for the verb's power, or for the narrower power to run
/// before it; with neither, the install is refused. (No hook after a verb may stop it, so none is asked there; that
/// a hook after the verb is not RUN under the narrower power is proved at the Gate's door, in `core-gate`.)
#[test]
fn a_blocking_hook_before_another_packs_verb_asks_the_verbs_power_or_the_power_to_run_before_it() {
    let send = n("mail.message.send");
    let tables = put_together(&core(), &[mail(Version::new(1, 0, 0))]).expect("the build");
    refused_with(check_install(&tables, &judge(HookAt::Before(on("mail.message.send")), &[])), words::BLOCKING_HOOK_ASKS_NO_POWER);
    check_install(&tables, &judge(HookAt::Before(on("mail.message.send")), &[send.clone()])).expect("the verb's own power");
    check_install(&tables, &judge(HookAt::Before(on("mail.message.send")), &[run_before(&send)])).expect("the power to run before the verb");
}
