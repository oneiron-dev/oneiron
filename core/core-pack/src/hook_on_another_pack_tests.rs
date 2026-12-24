//! A hook on a verb of ANOTHER pack, at the build and at the install (the packs' needs of the two policy packs):
//! the verb's pack may be absent, and a hook before the verb asks the power to run before it.

use crate::hooks::{run_before};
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

/// The power to run before a verb is taken for a verb of a PACK: a blocking hook before a verb of the core asks
/// that verb's own power, and the narrower power alone refuses the install (the second reading of the run that
/// built the power: the input of a core verb may carry what only the core is handed).
#[test]
fn a_blocking_hook_before_a_verb_of_the_core_asks_the_verbs_own_power_and_never_the_power_to_run_before_it() {
    let tables = put_together(&core(), &[]).expect("the build");
    let entry = tables.verbs.iter().find(|entry| entry.owner == CORE).expect("the core declares a verb");
    let (verb, power) = (entry.what.decl.name.clone(), entry.what.decl.power.clone());
    let before = |asks: &[Name]| judge(HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(verb.clone())], keys: vec![] }), asks);
    refused_with(check_install(&tables, &before(&[run_before(&verb)])), words::BLOCKING_HOOK_ASKS_NO_POWER);
    check_install(&tables, &before(&[power])).expect("the core verb's own power");
}

/// The twin for a verb IN FORCE (the second reading of the sixth run of the Gate's chain): a replace or an upgrade
/// of the verb's pack that gives the verb another power is checked the same way, against every blocking hook in
/// force that binds to it. The hook's pack asked for the power the verb was judged under; under the new power its
/// hook would be passed over on every act, so the upgrade is refused with the word the arrival has. With the power
/// to run before the verb, or the new power, it lands; an upgrade that leaves the power as it is asks nothing again.
#[test]
fn a_blocking_hook_on_a_verb_in_force_is_checked_again_when_an_upgrade_gives_the_verb_another_power() {
    let send = n("mail.message.send");
    let upgrades = |asks: &[Name], power: Option<&'static str>| {
        let hooked = judge(HookAt::Before(on("mail.message.send")), asks);
        let tables = put_together(&core(), &[mail(Version::new(1, 0, 0)), hooked.clone()]).expect("the hook's pack asks what the verb in force is judged under");
        let mut upgrade = mail(Version::new(1, 1, 0));
        upgrade.verbs.iter_mut().filter(|verb| verb.name == n("mail.message.send")).for_each(|verb| verb.power = power.map_or(verb.power.clone(), n));
        let asked: std::collections::BTreeSet<Name> = hooked.grant_asked.powers.clone();
        hooks_that_waited_ask_the_power(&tables, &upgrade, &|pack| if *pack == n("judge") { asked.clone() } else { Default::default() })
    };
    refused_with(upgrades(&[send.clone()], Some("mail.message.list")), words::BLOCKING_HOOK_ASKS_NO_POWER);
    upgrades(&[send.clone()], None).expect("the power did not change");
    upgrades(&[run_before(&send)], Some("mail.message.list")).expect("the power to run before the verb, whatever power the verb is judged under");
    upgrades(&[send.clone(), n("mail.message.list")], Some("mail.message.list")).expect("the new power");
}

// A waiting blocking hook the arriving pack never checks would be passed over on every act of its verb.
#[test]
fn a_blocking_hook_that_waited_for_a_verb_is_checked_against_its_power_when_the_verbs_pack_arrives() {
    let courier = {
        let mut d = Declaration::new(n("courier"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl { name: n("courier.rows"), guarded: false }];
        let mut send = VerbDecl::write(n("courier.send"), n("courier.form"), n("courier.form"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("courier.rows")]);
        send.power = n("courier.dispatch");
        d.verbs = vec![send];
        d
    };
    let arrives = |selector: VerbSelector, asks: &[Name]| {
        let waits = judge(HookAt::Before(selector), asks);
        let tables = put_together(&core(), &[waits.clone()]).expect("the hook waits for its verb's pack");
        let asked = waits.grant_asked.powers.clone();
        hooks_that_waited_ask_the_power(&tables, &courier, &|pack| if *pack == n("judge") { asked.clone() } else { Default::default() })
    };
    let exact_refused = refused_with(arrives(on("courier.send"), &[n("courier.send")]), words::BLOCKING_HOOK_ASKS_NO_POWER);
    assert!(exact_refused.why.contains("courier.send"), "exact arrival names the waited-for verb: {exact_refused}");
    arrives(on("courier.send"), &[run_before(&n("courier.send"))]).expect("exact arrival: the power to run before the verb");
    arrives(on("courier.send"), &[n("courier.dispatch")]).expect("exact arrival: the power the verb is judged under");
    let under = || VerbSelector { verbs: vec![VerbPattern::Under(n("courier"))], keys: vec![] };
    let prefix_refused = refused_with(arrives(under(), &[]), words::BLOCKING_HOOK_ASKS_NO_POWER);
    assert!(prefix_refused.why.contains("courier.send"), "prefix arrival names the verb brought under it: {prefix_refused}");
    arrives(under(), &[run_before(&n("courier.send"))]).expect("prefix arrival: the power to run before the verb");
    arrives(under(), &[n("courier.dispatch")]).expect("prefix arrival: the power the verb is judged under");
}

#[test]
fn a_blocking_hook_exact_check_ignores_the_packs_own_removed_verb_in_pre_commit_tables() {
    let mut v1 = Declaration::new(n("judge"), Version::new(1, 0, 0));
    v1.body = BodyForm::Compiled;
    v1.effects = vec![EffectDecl { name: n("judge.rows"), guarded: false }];
    let mut step = VerbDecl::write(
        n("judge.step"),
        n("judge.form"),
        n("judge.form"),
        n("checkin.class.reversible_work"),
        Undo::Unstated,
        &[n("judge.rows")],
    );
    step.power = n("judge.keep");
    let keep = VerbDecl::read(n("judge.keep"), n("judge.form"), n("judge.form"));
    v1.verbs = vec![step, keep.clone()];

    let pre_commit = put_together(&core(), &[v1]).expect("v1 in force");
    let clean = put_together(&core(), &[]).expect("clean core tables");

    // v2 removes `judge.step` while leaving a blocking hook on `Exact(judge.step)`: pre-commit
    // `tables.verbs` must not leak v1's stale `judge.keep` power into `check_install`.
    let make_v2 = |asks: &[Name]| {
        let mut d = judge(HookAt::Before(on("judge.step")), asks);
        d.version = Version::new(1, 1, 0);
        d.effects = vec![EffectDecl { name: n("judge.rows"), guarded: false }];
        d.verbs = vec![keep.clone()];
        d
    };

    let asks_verb_name = make_v2(&[n("judge.step")]);
    refused_with(check_install(&clean, &asks_verb_name), words::UNKNOWN_REFERENCE);
    refused_with(check_install(&pre_commit, &asks_verb_name), words::UNKNOWN_REFERENCE);

    let asks_none = make_v2(&[]);
    let clean_err =
        refused_with(check_install(&clean, &asks_none), words::BLOCKING_HOOK_ASKS_NO_POWER);
    let pre_err =
        refused_with(check_install(&pre_commit, &asks_none), words::BLOCKING_HOOK_ASKS_NO_POWER);
    assert!(
        !pre_err.why.contains("judge.keep"),
        "must not cite stale own-pack power: {pre_err}"
    );
    assert_eq!(pre_err.why, clean_err.why);
}
