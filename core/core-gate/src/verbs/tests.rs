//! The tests of the table of verbs (`core_gate_read::verbs`) that build it from this crate's tables of declarations
//! (`tables::tests`): they stood in `verbs.rs` before the Gate was cut in three, and a test below this crate cannot name it.

use super::*;
use crate::tables::tests::{apply, core, core_verbs, install_active, mail, n, place, store_with_core, words_pack};
use crate::tables::{build_tables, jobs_for_schedule};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use core_pack_api::CompiledBody;
use core_pack::{CORE, Here, Tables};
use core_rows::store::View;
use core_store::Store;
use std::sync::Arc;

struct Body {
    pin: Pin,
}
impl CompiledBody for Body {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, _: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Ok(Answer::default())
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
fn body_of(decl: &Declaration) -> Arc<dyn CompiledBody + Send + Sync> {
    Arc::new(Body { pin: decl.pin() })
}

fn table_for(store: &Store, compiled: &[Declaration], bodies: &[Arc<dyn CompiledBody + Send + Sync>]) -> (Tables, VerbTable) {
    let tables = build_tables(&core(), compiled, &store.snapshot()).expect("the tables");
    let verbs = build_verb_table(&tables, &core_verbs(), bodies, &store.snapshot()).expect("the table of verbs");
    (tables, verbs)
}

#[test]
fn every_core_verb_gets_its_body() {
    let (store, _w) = store_with_core();
    let (tables, verbs) = table_for(&store, &[], &[]);
    let declared = tables.verbs_of(&CORE).count();
    assert_eq!(declared, core_verbs().len());
    assert_eq!(verbs.of_pack(&CORE).count(), declared);
    assert!(verbs.of_pack(&CORE).all(|r| matches!(r.body, VerbBody::Core(_))));
    assert!(verbs.runs_here(&CORE));
    let install = verbs.get(&core_pack::verbs::INSTALL).expect("pack.install");
    assert_eq!(install.owner, CORE);
    assert_eq!(verbs.by_power(&core_pack::verbs::INSTALL).count(), 1);
}

#[test]
fn a_declared_core_verb_with_no_body_refuses_the_build() {
    let (store, _w) = store_with_core();
    let tables = build_tables(&core(), &[], &store.snapshot()).unwrap();
    let mut bodies = core_verbs();
    bodies.retain(|v| v.decl.name != core_pack::verbs::REMOVE);
    let r = build_verb_table(&tables, &bodies, &[], &store.snapshot()).err().expect("refused");
    assert!(r.why.contains("no body"), "{r}");
}

#[test]
fn a_core_body_whose_declaration_is_missing_or_other_refuses_the_build() {
    let (store, _w) = store_with_core();
    let tables = build_tables(&core(), &[], &store.snapshot()).unwrap();
    let mut bodies = core_verbs();
    let extra = crate::types::CoreVerb { decl: core_pack_api::VerbDecl::read(n("gate.undeclared"), n("gate.x"), n("gate.y")), run: bodies[0].run };
    bodies.push(extra);
    let r = build_verb_table(&tables, &bodies, &[], &store.snapshot()).err().expect("refused");
    assert!(r.why.contains("does not declare"), "{r}");
    let mut bodies = core_verbs();
    bodies[0].decl.answer_not_kept = !bodies[0].decl.answer_not_kept;
    let r = build_verb_table(&tables, &bodies, &[], &store.snapshot()).err().expect("refused");
    assert!(r.why.contains("another declaration"), "{r}");
}

#[test]
fn a_body_with_no_install_is_inert() {
    let (store, _w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let (tables, verbs) = table_for(&store, std::slice::from_ref(&m), &[body_of(&m)]);
    assert_eq!(tables.verbs_of(&n("mail")).count(), 2, "declared by the build");
    assert!(verbs.get(&n("mail.message.send")).is_none(), "not in the table of verbs");
    assert_eq!(verbs.here_of(&n("mail")), None);
    assert!(!jobs_for_schedule(&tables, &verbs).contains(&n("mail.sweep")));
}

#[test]
fn pk_4_a_packs_verbs_and_jobs_run_here_only_when_installed_on_and_the_body_matches_the_pin() {
    let (store, mut w) = store_with_core();
    let m = mail(Version::new(1, 0, 0));
    let compiled = std::slice::from_ref(&m);

    // Installed, as a candidate: nothing of it runs.
    let (_, b) = core_pack::install(&store.snapshot(), &m, place()).unwrap();
    apply(&mut w, b);
    let (_, verbs) = table_for(&store, compiled, &[body_of(&m)]);
    assert_eq!(verbs.here_of(&n("mail")), Some(Here::Candidate));
    assert!(verbs.get(&n("mail.message.send")).is_none());

    // Its test passes: active, and the body here matches the pin.
    let verdict = core_pack::Verdict { hash: m.content_hash(), passed: true };
    apply(&mut w, core_pack::record_verdict(&store.snapshot(), &n("mail"), verdict, place()).unwrap());
    let (tables, verbs) = table_for(&store, compiled, &[body_of(&m)]);
    assert!(matches!(verbs.get(&n("mail.message.send")).map(|r| &r.body), Some(VerbBody::Pack(_))));
    assert_eq!(verbs.of_pack(&n("mail")).count(), 2);
    assert!(jobs_for_schedule(&tables, &verbs).contains(&n("mail.sweep")));

    // The body here was built for another pin: its verbs are passed on, its jobs do not run here.
    let other = mail(Version::new(1, 1, 0));
    let (tables, verbs) = table_for(&store, compiled, &[body_of(&other)]);
    assert_eq!(verbs.here_of(&n("mail")), Some(Here::PassedOn));
    assert!(matches!(verbs.get(&n("mail.message.send")).map(|r| &r.body), Some(VerbBody::NotHere)));
    assert!(!jobs_for_schedule(&tables, &verbs).contains(&n("mail.sweep")));
    // No body at all: the same.
    let (_, verbs) = table_for(&store, compiled, &[]);
    assert!(matches!(verbs.get(&n("mail.message.list")).map(|r| &r.body), Some(VerbBody::NotHere)));

    // Switched off: not in the table.
    apply(&mut w, core_pack::switch_off(&store.snapshot(), &n("mail"), place()).unwrap());
    let (tables, verbs) = table_for(&store, compiled, &[body_of(&m)]);
    assert!(verbs.get(&n("mail.message.send")).is_none());
    assert!(!verbs.runs_here(&n("mail")));
    assert!(jobs_for_schedule(&tables, &verbs).contains(&core_checkin::JOB_RUNG_WAIT), "the core's jobs stay");

    // Removed: not in the table either.
    apply(&mut w, core_pack::remove(&store.snapshot(), &n("mail"), place()).unwrap());
    let (_, verbs) = table_for(&store, compiled, &[body_of(&m)]);
    assert_eq!(verbs.here_of(&n("mail")), Some(Here::Removed));
    assert!(verbs.get(&n("mail.message.send")).is_none());
}

#[test]
fn pk_4_an_installed_pack_that_was_left_out_has_no_verbs_and_the_others_keep_theirs() {
    let (store, mut w) = store_with_core();
    install_active(&store, &mut w, &words_pack("notes.extra"));
    let m = mail(Version::new(1, 0, 0));
    install_active(&store, &mut w, &m);
    let (tables, verbs) = table_for(&store, &[words_pack("notes"), m.clone()], &[body_of(&m)]);
    assert!(tables.verbs_of(&n("notes.extra")).next().is_none());
    assert!(matches!(verbs.get(&n("mail.message.send")).map(|r| &r.body), Some(VerbBody::Pack(_))));
    assert_eq!(verbs.len(), core_verbs().len() + 2);
}
