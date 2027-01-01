//! G1 and G2. Only the core calls a filler's port entry or the verb of a hearing job.
use crate::tests::{core, n, refused_with, rejects};
use crate::{Access, BodyForm, Callers, Declaration, EffectDecl, PortDecl, PortOperation, Reach,
    Undo, VerbDecl, Version, put_together, validate, words};
use core_decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_decls::schedule::{JobDecl, RunsOn};
use core_rows::store::{KindDecl, Shape};

fn board() -> Declaration {
    let mut d = Declaration::new(n("board"), Version::new(1, 0, 0));
    let form = n("board.form");
    let inside = |op| PortOperation::new(n(op), Reach::Inside, form.clone(), form.clone());
    let port = PortDecl::new(n("board.platform"), form.clone(), form.clone())
        .with(inside("board.platform.encode"))
        .with(inside("board.platform.post"));
    d.ports_offered.push(port);
    d
}

fn alpha() -> Declaration {
    let mut d = Declaration::new(n("alpha"), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.effects.push(EffectDecl { name: n("alpha.keep"), guarded: false });
    d
}

fn filler() -> Declaration {
    let mut d = alpha();
    let entry = |name, operation| {
        VerbDecl::write(n(name), n("alpha.form"), n("alpha.form"), REVERSIBLE_WORK, Undo::OneWay, &[n("alpha.keep")])
            .filling(n("board.platform"), n(operation))
    };
    d.verbs = vec![entry("alpha.encode", "board.platform.encode"), entry("alpha.post", "board.platform.post")];
    d.ports_filled.push(n("board.platform"));
    d
}

#[test]
fn g1_a_verb_that_fills_a_port_operation_is_an_entry_of_a_port_its_pack_lists() {
    use words::FILLER_ENTRY;
    validate(&filler()).unwrap();
    let waiting = put_together(&core(), &[filler()]).unwrap().waiting;
    assert!(!waiting.is_empty() && waiting.iter().all(|w| w.name == n("board.platform")));
    assert!(put_together(&core(), &[filler(), board()]).unwrap().waiting.is_empty());

    rejects(filler(), FILLER_ENTRY, |d| d.verbs[0].callers = Callers::HoldersOfPower);
    rejects(filler(), FILLER_ENTRY, |d| d.ports_filled.clear());
    rejects(filler(), words::DECLARED_TWICE, |d| d.verbs[1].fills = d.verbs[0].fills.clone());
    rejects(filler(), FILLER_ENTRY, |d| d.verbs[1].on_outcome = Some(n("alpha.encode")));
    rejects(filler(), FILLER_ENTRY, |d| d.verbs[0].fills.as_mut().unwrap().filler = Some(n("alpha")));
    let mut wrong = filler();
    wrong.verbs[1].fills.as_mut().unwrap().operation = n("board.platform.psot");
    refused_with(put_together(&core(), &[wrong, board()]), words::NO_SUCH_OPERATION);
}

#[test]
fn g1_an_entry_that_fills_an_operation_that_leaves_the_vault_is_refused() {
    let op = n("board.platform.send");
    let mut own = board();
    let send = PortOperation::new(op.clone(), Reach::EffectOutside, n("board.form"), n("board.form"));
    own.ports_offered[0] = own.ports_offered[0].clone().with(send);
    let mut outside = filler();
    outside.verbs[1].fills.as_mut().unwrap().operation = op.clone();
    refused_with(put_together(&core(), &[outside, own.clone()]), words::FILLER_ENTRY);
    put_together(&core(), &[filler(), own.clone()]).expect("inside operations");

    own.body = BodyForm::Compiled;
    own.ports_filled.push(n("board.platform"));
    let verb = VerbDecl::read(n("board.send"), n("board.form"), n("board.form"));
    own.verbs.push(verb.filling(n("board.platform"), op));
    refused_with(validate(&own), words::FILLER_ENTRY);
}

#[test]
fn g2_the_job_that_hears_has_one_entry_only_the_core_calls() {
    use words::HEARING_ENTRY;
    let entry = |name| {
        let mut v = VerbDecl::write(n(name), n("alpha.form"), n("alpha.form"),
            STANDING_GRANT_WORK, Undo::Unstated, &[n("alpha.keep")]);
        v.callers = Callers::CoreOnly;
        v
    };
    let mut d = alpha();
    d.kinds.push(KindDecl::new(n("alpha.note"), n("alpha.note"), Shape::Table));
    d.hears.push(n("alpha.note"));
    d.verbs.push(entry("alpha.heard"));
    d.jobs.push(JobDecl::hearing(n("alpha.heard")));
    validate(&d).unwrap();
    let tables = put_together(&core(), std::slice::from_ref(&d)).unwrap();
    assert_eq!(tables.hears[&n("alpha")], [n("alpha.note")]);

    for class in [STANDING_GRANT_WORK, REVERSIBLE_WORK] {
        rejects(d.clone(), HEARING_ENTRY, |d| d.verbs[0].access = Access::Write { class, undo: Undo::OneWay });
    }
    rejects(d.clone(), HEARING_ENTRY, |d| d.verbs[0].callers = Callers::HoldersOfPower);
    rejects(d.clone(), HEARING_ENTRY, |d| d.hears.clear());
    rejects(d.clone(), HEARING_ENTRY, |d| d.verbs.clear());
    rejects(d.clone(), HEARING_ENTRY, |d| {
        d.verbs.push(entry("alpha.heard_too"));
        d.jobs.push(JobDecl::hearing(n("alpha.heard_too")));
    });
    rejects(d, core_schedule::words::BAD_DECLARATION, |d| d.jobs[0].runs_on = RunsOn::EveryMachine);
}
