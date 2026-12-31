//! The tests of the table of verbs (`core_gate_read::verbs`) that build it from this crate's tables of declarations
//! (`tables::tests`): they stood in `verbs.rs` before the Gate was cut in three, and a test below this crate cannot name it.

use super::*;
use crate::tables::tests::{
    apply, core, core_verbs, install_active, mail, n, place, store_with_core,
};
use crate::tables::{build_tables, jobs_for_schedule};
use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, Answer, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
use core_pack_api::{BodyForm, ContentHash, VerbDecl};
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
fn wasm_requires_the_runner_even_with_a_linked_body_claiming_its_pin() {
    let (store, mut w) = store_with_core();
    let module = ContentHash::of(b"component");
    let mut pack = mail(Version::new(1, 0, 0));
    pack.body = BodyForm::Wasm { module };
    install_active(&store, &mut w, &pack);
    let (_, verbs) = table_for(&store, &[], &[body_of(&pack)]);
    assert_eq!(verbs.here_of(&pack.name), Some(Here::PassedOn));
    let name = n("mail.message.list");
    assert!(matches!(verbs.get(&name).unwrap().body, VerbBody::NotHere));

    verbs.attach_runner();
    assert_eq!(verbs.here_of(&pack.name), Some(Here::Active));
    let row = verbs.get(&name).unwrap();
    assert!(matches!(row.body, VerbBody::Wasm { module: pin } if pin == module));
    let verb = &row.entry.decl;
    assert_eq!(
        verbs
            .sandbox_imports(&pack.name, module, verb)
            .unwrap_err()
            .word,
        crate::words::STALE
    );
    let stale = ContentHash::of(b"previous component");
    assert_eq!(
        verbs
            .wasm_imports(&pack.name, stale, verb)
            .unwrap_err()
            .word,
        crate::words::STALE
    );
}

#[test]
fn only_a_javascript_pin_can_supply_sandbox_hook_source() {
    let (store, mut w) = store_with_core();
    let code = ContentHash::of(b"shared bytes");
    let version = Version::new(1, 0, 0);
    let mut js = Declaration::new(n("script"), version);
    js.body = BodyForm::Sandboxed { code };
    let mut wasm = Declaration::new(n("component"), version);
    wasm.body = BodyForm::Wasm { module: code };
    install_active(&store, &mut w, &js);
    install_active(&store, &mut w, &wasm);
    let (_, verbs) = table_for(&store, &[], &[]);
    verbs.attach_runner();
    assert_eq!(verbs.sandbox_code(&js.name), Some(code));
    assert_eq!(verbs.sandbox_code(&wasm.name), None);
}

/// Need G32 (PK6, PK22): an organ pack in force is passed on until the Gate's organ host has the build it pins, and
/// then its verbs and jobs run here. The runner and the organ host are bound apart: either may come first, and
/// neither undoes what the other bound.
#[test]
fn up5_organ_and_runner_attach_in_either_order() {
    let (store, mut w) = store_with_core();
    let build = ContentHash::of(b"the organ's build");
    let mut organ = mail(Version::new(1, 0, 0));
    organ.body = BodyForm::Organ { build };
    let mut sandbox = Declaration::new(n("lamp"), Version::new(1, 0, 0));
    sandbox.body = BodyForm::Sandboxed {
        code: ContentHash::of(b"the lamp's code"),
    };
    sandbox.verbs = vec![VerbDecl::read(n("lamp.look"), n("lamp.query"), n("lamp.seen"))];
    install_active(&store, &mut w, &organ);
    install_active(&store, &mut w, &sandbox);
    let body = |verbs: &VerbTable, verb| verbs.get(&n(verb)).map(|row| row.body.clone());
    let has_build: &dyn Fn(&ContentHash) -> bool = &|pinned| *pinned == build;

    for organ_first in [true, false] {
        let (tables, verbs) = table_for(&store, &[], &[]);
        assert!(matches!(body(&verbs, "mail.message.send"), Some(VerbBody::NotHere)));
        assert_eq!(verbs.here_of(&n("mail")), Some(Here::PassedOn));
        assert!(!jobs_for_schedule(&tables, &verbs).contains(&n("mail.sweep")));
        if organ_first {
            verbs.attach_organ_host(has_build);
            verbs.attach_runner();
        } else {
            verbs.attach_runner();
            verbs.attach_organ_host(has_build);
        }
        let sent = body(&verbs, "mail.message.send");
        assert!(matches!(sent, Some(VerbBody::Organ { build: pinned }) if pinned == build));
        assert_eq!(verbs.here_of(&n("mail")), Some(Here::Active));
        assert!(jobs_for_schedule(&tables, &verbs).contains(&n("mail.sweep")));
        assert!(matches!(body(&verbs, "lamp.look"), Some(VerbBody::Sandboxed { .. })));
        assert!(verbs.runs_here(&n("mail")) && verbs.runs_here(&n("lamp")));
    }

    // A host that did not declare the pinned build: the pack stays passed on.
    let (_, verbs) = table_for(&store, &[], &[]);
    verbs.attach_organ_host(&|_| false);
    assert!(matches!(body(&verbs, "mail.message.send"), Some(VerbBody::NotHere)));
    assert!(!verbs.runs_here(&n("mail")));
}
