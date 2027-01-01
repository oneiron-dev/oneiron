//! Blocking hooks on other packs must still be authorized when a verb arrives or changes power.
use crate::hooks::run_before;
use crate::tests::{core, mail, n, notes, refused_with};
use crate::words::{BLOCKING_HOOK_ASKS_NO_POWER, UNKNOWN_REFERENCE};
use crate::*;
use core_base::register::{Name, Refusal};

fn judge(pattern: VerbPattern, asks: &[Name]) -> Declaration {
    let mut d = Declaration::new(n("judge"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.hooks.push(HookDecl {
        name: n("judge.rule"),
        at: HookAt::Before(VerbSelector { verbs: vec![pattern], keys: vec![] }),
        actors: vec![],
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Skip],
    });
    d.grant_asked.powers.extend(asks.iter().cloned());
    d
}

fn exact(verb: &'static str) -> VerbPattern {
    VerbPattern::Exact(n(verb))
}

#[test]
fn a_hook_on_a_verb_of_a_pack_that_is_not_in_the_build_waits_for_that_pack() {
    let send = n("courier.send");
    let waits = judge(exact("courier.send"), &[run_before(&send)]);
    let tables = put_together(&core(), std::slice::from_ref(&waits)).unwrap();
    assert!(tables.hooks_on(&send, Phase::Before).any(|h| h.decl.name == n("judge.rule")));
    assert_eq!(tables.waiting, [NameUsed { table: NameTable::Verb, name: send, by: n("judge.rule") }]);
    let alone = put_together(&core(), &[notes()]).unwrap();
    assert_eq!(check_install(&alone, &waits).unwrap(), tables.waiting);

    let mut hears = mail(Version::new(1, 0, 0));
    hears.hears.push(n("notes.note"));
    let told = put_together(&core(), &[hears]).unwrap().waiting;
    assert!(told.contains(&NameUsed { table: NameTable::Kind, name: n("notes.note"), by: n("mail") }));
    let misspelt = judge(exact("notes.nothing"), &[run_before(&n("notes.nothing"))]);
    refused_with(put_together(&core(), &[misspelt, notes()]), UNKNOWN_REFERENCE);
}

#[test]
fn a_blocking_hook_before_another_packs_verb_asks_the_verbs_power_or_the_power_to_run_before_it() {
    let tables = put_together(&core(), &[mail(Version::new(1, 0, 0))]).unwrap();
    let install = |asks: &[Name]| check_install(&tables, &judge(exact("mail.message.send"), asks));
    refused_with(install(&[]), BLOCKING_HOOK_ASKS_NO_POWER);
    let send = n("mail.message.send");
    install(&[run_before(&send)]).unwrap();
    install(&[send]).unwrap();
}

#[test]
fn a_blocking_hook_before_a_verb_of_the_core_asks_the_verbs_own_power_and_never_the_power_to_run_before_it() {
    let tables = put_together(&core(), &[]).unwrap();
    let verb = &tables.verbs.iter().find(|e| e.owner == CORE).unwrap().what.decl;
    let before = |power| judge(VerbPattern::Exact(verb.name.clone()), &[power]);
    refused_with(check_install(&tables, &before(run_before(&verb.name))), BLOCKING_HOOK_ASKS_NO_POWER);
    check_install(&tables, &before(verb.power.clone())).unwrap();
}

fn revisit(mut installed: Vec<Declaration>, hook: Declaration, arriving: &Declaration) -> Result<(), Refusal> {
    let asks = hook.grant_asked.powers.clone();
    installed.push(hook);
    let tables = put_together(&core(), &installed).unwrap();
    hooks_that_waited_ask_the_power(&tables, arriving, &|pack| {
        if *pack == n("judge") { asks.clone() } else { Default::default() }
    })
}

#[test]
fn a_blocking_hook_on_a_verb_in_force_is_checked_again_when_an_upgrade_gives_the_verb_another_power() {
    let send = n("mail.message.send");
    let list = n("mail.message.list");
    let upgrade = |asks: &[Name], power: &Name| {
        let mut newer = mail(Version::new(1, 1, 0));
        newer.verbs.iter_mut().find(|v| v.name == send).unwrap().power = power.clone();
        revisit(vec![mail(Version::new(1, 0, 0))], judge(exact("mail.message.send"), asks), &newer)
    };
    let old = std::slice::from_ref(&send);
    refused_with(upgrade(old, &list), BLOCKING_HOOK_ASKS_NO_POWER);
    upgrade(old, &send).unwrap();
    upgrade(&[run_before(&send)], &list).unwrap();
    upgrade(&[send.clone(), list.clone()], &list).unwrap();
}

#[test]
fn a_blocking_hook_that_waited_for_a_verb_is_checked_against_its_power_when_the_verbs_pack_arrives() {
    let mut courier = Declaration::new(n("courier"), Version::new(1, 0, 0));
    courier.body = BodyForm::Compiled;
    courier.effects.push(EffectDecl { name: n("courier.rows"), guarded: false });
    let mut send = VerbDecl::write(n("courier.send"), n("courier.form"), n("courier.form"),
        core_decls::checkin::classes::REVERSIBLE_WORK, Undo::Unstated, &[n("courier.rows")]);
    send.power = n("courier.dispatch");
    courier.verbs.push(send);
    for pattern in [exact("courier.send"), VerbPattern::Under(n("courier"))] {
        let arrives = |asks: &[Name]| revisit(vec![], judge(pattern.clone(), asks), &courier);
        for wrong in [&[][..], &[n("courier.send")]] {
            let error = refused_with(arrives(wrong), BLOCKING_HOOK_ASKS_NO_POWER);
            assert!(error.why.contains("courier.send"), "{pattern:?}: {error}");
        }
        arrives(&[run_before(&n("courier.send"))]).unwrap();
        arrives(&[n("courier.dispatch")]).unwrap();
    }
}

#[test]
fn a_blocking_hook_exact_check_ignores_the_packs_own_removed_verb_in_pre_commit_tables() {
    let mut old = Declaration::new(n("judge"), Version::new(1, 0, 0));
    old.body = BodyForm::Compiled;
    old.effects.push(EffectDecl { name: n("judge.rows"), guarded: false });
    let mut step = VerbDecl::write(n("judge.step"), n("judge.form"), n("judge.form"),
        core_decls::checkin::classes::REVERSIBLE_WORK, Undo::Unstated, &[n("judge.rows")]);
    step.power = n("judge.keep");
    let keep = VerbDecl::read(n("judge.keep"), n("judge.form"), n("judge.form"));
    old.verbs = vec![step, keep.clone()];

    let mut next = judge(exact("judge.step"), &[]);
    next.version = Version::new(1, 1, 0);
    next.effects = old.effects.clone();
    next.verbs.push(keep);
    let mut errors = Vec::new();
    for packs in [vec![], vec![old]] {
        let tables = put_together(&core(), &packs).unwrap();
        next.grant_asked.powers.clear();
        let refusal = refused_with(check_install(&tables, &next), BLOCKING_HOOK_ASKS_NO_POWER);
        assert!(!refusal.why.contains("judge.keep"));
        errors.push(refusal.why);
        next.grant_asked.powers.insert(n("judge.step"));
        refused_with(check_install(&tables, &next), UNKNOWN_REFERENCE);
    }
    assert_eq!(errors[0], errors[1]);
}
