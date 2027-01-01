//! Need G4, the install's side: what a declaration may say of a kind of work and its entry.

use crate::tests::{n, rejects};
use crate::{validate, words};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, Undo, VerbDecl, Version, WorkDecl};

fn entry(class: &'static str) -> VerbDecl {
    VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(n("mill.grind"), n("mill.form"), n("mill.form"), n(class), Undo::Unstated, &[n("mill.keep")]) }
}

#[test]
fn g4_a_kind_of_work_has_one_entry_only_the_core_calls() {
    use words::WORK_ENTRY;
    let mut d = Declaration::new(n("mill"), Version::new(1, 0, 0));
    assert!(!d.encode().windows(4).any(|w| w == b"work"), "no work field in old bytes");
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl { name: n("mill.keep"), guarded: false });
    d.verbs.push(entry("checkin.class.standing_grant_work"));
    d.work.push(WorkDecl::new(n("mill.grind")).may_be_taken_again(&[n("mill.jammed")]));
    validate(&d).unwrap();
    assert_eq!(Declaration::decode(&d.encode()).unwrap().work, d.work);
    rejects(d.clone(), WORK_ENTRY, |d| d.verbs.clear());
    rejects(d.clone(), words::HEARING_ENTRY, |d| d.verbs[0].callers = Callers::HoldersOfPower);
    for callers in [Callers::CoreOnly, Callers::HoldersOfPower] {
        rejects(d.clone(), WORK_ENTRY, |d| {
            d.verbs[0] = VerbDecl { callers, ..entry("checkin.class.reversible_work") };
        });
    }
    rejects(d, words::DECLARED_TWICE, |d| d.work.push(WorkDecl::new(n("mill.grind"))));
}

#[test]
fn a_read_that_is_recorded_names_a_plain_table_of_its_own_pack() {
    use core_rows::store::{KindDecl, Shape};
    let with = |verb: VerbDecl, kind: Option<KindDecl>| {
        let mut d = Declaration::new(n("ledger"), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl { name: n("ledger.keep"), guarded: false }];
        d.kinds = kind.into_iter().collect();
        d.verbs = vec![verb];
        validate(&d).map_err(|refusal| refusal.word)
    };
    let search = || VerbDecl::read(n("ledger.search"), n("ledger.form"), n("ledger.form")).logged_in(n("ledger.read_log"));
    let table = || KindDecl::new(n("ledger.read_log"), n("ledger.read_log"), Shape::Table);
    assert_eq!(with(search(), Some(table())), Ok(()));
    assert_eq!(with(search(), None), Err(words::LOGGED_READ), "no kind of that name");
    assert_eq!(with(search(), Some(KindDecl::new(n("ledger.read_log"), core_rows::memory::TABLE_RECORD, Shape::Record))), Err(words::LOGGED_READ), "a record Memory keeps is no plain table");
    let write = VerbDecl::write(n("ledger.search"), n("ledger.form"), n("ledger.form"), n("checkin.class.reversible_work"), Undo::Unstated, &[n("ledger.keep")]).logged_in(n("ledger.read_log"));
    assert_eq!(with(write, Some(table())), Err(words::LOGGED_READ), "a write");
}
