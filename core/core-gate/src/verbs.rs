//! G2: the table of verbs for the bodies this machine has (step 2, 4.4 `open`; step 3, 1.16
//! PK-4; DESIGN.md 4.5 "Two lists meet when a vault opens"): built at `open` from the tables of
//! declarations, the catalogue rows and the compiled bodies handed in; built again from the marker
//! an install commits (`core_pack::WORK_REBUILD_VERB_TABLE`).
//!
//! SEAM (keep the names and signatures): [`VerbRow`], [`VerbBody`], [`VerbTable::get`].
//!
//! For the builders of `open`, `call`, `tick` and `receive`: [`build_verb_table`];
//! [`VerbTable::iter`], [`VerbTable::of_pack`], [`VerbTable::by_power`], [`VerbTable::here_of`],
//! [`VerbTable::runs_here`]; and `tables::jobs_for_schedule`, which reads `runs_here`.

use crate::types::{CoreVerb, CoreVerbFn};
use core_pack::{BodyHere, CORE, CompiledBody, Here, Tables};
use core_base::register::{Name, Refusal};
use core_store::View;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The body of a verb on this machine.
#[derive(Clone)]
pub enum VerbBody {
    /// One of the core's own verbs.
    Core(CoreVerbFn),
    /// A compiled pack's body (DESIGN.md 4.6, the fourth form; OPEN[S1-Q3]).
    Pack(Arc<dyn core_pack::CompiledBody + Send + Sync>),
    /// Declared, installed and on, but the body is not on this machine or does not match the pin:
    /// the verb is passed on to a machine that has it, or reported as not available here.
    NotHere,
}

/// One verb as the Gate runs it.
#[derive(Clone)]
pub struct VerbRow {
    pub entry: core_pack::VerbEntry,
    /// The pack that declared it (`core` for the core's own).
    pub owner: Name,
    pub body: VerbBody,
}

#[derive(Clone, Default)]
pub struct VerbTable {
    pub(crate) rows: BTreeMap<Name, VerbRow>,
    /// What each installed pack is on this machine (`core_pack::here`), the core included (always
    /// active). A pack with no catalogue row is not here: a body with no install is inert.
    pub(crate) packs: BTreeMap<Name, Here>,
}

impl VerbTable {
    pub fn get(&self, verb: &Name) -> Option<&VerbRow> {
        self.rows.get(verb)
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    /// Every verb in the table, by name.
    pub fn iter(&self) -> impl Iterator<Item = &VerbRow> {
        self.rows.values()
    }
    /// The verbs one pack (or `core`) declared, by name.
    pub fn of_pack<'a>(&'a self, pack: &'a Name) -> impl Iterator<Item = &'a VerbRow> + 'a {
        self.rows.values().filter(move |r| &r.owner == pack)
    }
    /// The verbs a caller's Grant reaches by naming this power (a power is a verb's name unless the
    /// declaration says another: ARCH-0082 `#powers-title`).
    pub fn by_power<'a>(&'a self, power: &'a Name) -> impl Iterator<Item = &'a VerbRow> + 'a {
        self.rows.values().filter(move |r| &r.entry.decl.power == power)
    }
    /// What the pack is on this machine; `None` when the vault has not installed it.
    pub fn here_of(&self, pack: &Name) -> Option<Here> {
        self.packs.get(pack).copied()
    }
    /// PK-4: the pack's verbs and jobs run on this machine.
    pub fn runs_here(&self, pack: &Name) -> bool {
        self.here_of(pack).is_some_and(Here::runs_here)
    }
}

fn refused(why: String) -> Refusal {
    Refusal::new(crate::words::CANNOT_OPEN, why)
}

/// The table of verbs for the bodies this machine has.
///
/// - The core's own verbs get [`VerbBody::Core`]. Each body in `core_verbs` must have its
///   declaration in the tables, under `core`, in the same form; each verb the core declares must
///   have a body. Either missing refuses the build: the core cannot run without its own verbs.
/// - A pack's verb gets [`VerbBody::Pack`] only when the pack is installed, switched on and a body
///   here matches the pin in force (PK-4, `core_pack::here`). Installed and on with no matching
///   body: [`VerbBody::NotHere`]. Switched off, a candidate, removed, two pins apart with none in
///   force, or not installed: the verb is not in the table.
/// - A body with no install is inert (DESIGN.md 4.5).
pub fn build_verb_table(
    tables: &Tables,
    core_verbs: &[CoreVerb],
    bodies: &[Arc<dyn CompiledBody + Send + Sync>],
    catalogue: &dyn View,
) -> Result<VerbTable, Refusal> {
    let mut table = VerbTable::default();

    let mut core_bodies: BTreeMap<&Name, &CoreVerb> = BTreeMap::new();
    for verb in core_verbs {
        let name = &verb.decl.name;
        if core_bodies.insert(name, verb).is_some() {
            return Err(refused(format!("the core has two bodies for its verb {name}")));
        }
        match tables.verbs.declared(name) {
            None => return Err(refused(format!("the core has a body for {name}, which its declaration does not declare"))),
            Some(d) if d.owner != CORE => {
                return Err(refused(format!("the core has a body for {name}, which the pack {} declares", d.owner)));
            }
            Some(d) if d.what.decl != verb.decl => {
                return Err(refused(format!("the core's body for {name} was built for another declaration of it")));
            }
            Some(_) => {}
        }
    }
    for declared in tables.verbs.iter().filter(|d| d.owner == CORE) {
        let body = core_bodies
            .get(&declared.name)
            .ok_or_else(|| refused(format!("the core declares the verb {} and has no body for it", declared.name)))?;
        table.rows.insert(
            declared.name.clone(),
            VerbRow { entry: declared.what.clone(), owner: CORE, body: VerbBody::Core(body.run) },
        );
    }
    table.packs.insert(CORE, Here::Active);

    // The two lists that meet when a vault opens: the bodies this machine has, and the catalogue.
    let here_list: Vec<BodyHere> = bodies
        .iter()
        .map(|b| {
            let pin = b.pin();
            BodyHere { name: pin.name, version: pin.version, hash: pin.hash }
        })
        .collect();
    let (rows, _unreadable) = core_pack::read_catalogue(catalogue);
    for row in rows {
        let pack = row.name().clone();
        if pack == CORE {
            continue;
        }
        let here = core_pack::here(&row, &here_list);
        table.packs.insert(pack.clone(), here);
        let body = match here {
            Here::Active => row.pin_in_force().and_then(|pin| bodies.iter().find(|b| b.pin() == pin).cloned()),
            Here::PassedOn => None,
            Here::NoPinInForce | Here::Candidate | Here::Off | Here::Removed => continue,
        };
        // TRIAL[gate-g2-9]: the bodies handed in are compiled ones only; a sandboxed or organ pack's verbs are `NotHere` until the host lists its runner's bodies.
        for entry in tables.verbs_of(&pack) {
            let body = match &body {
                Some(b) => VerbBody::Pack(b.clone()),
                None => VerbBody::NotHere,
            };
            table.rows.insert(entry.decl.name.clone(), VerbRow { entry: entry.clone(), owner: pack.clone(), body });
        }
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tables::tests::{apply, core, core_verbs, install_active, mail, n, place, store_with_core, words_pack};
    use crate::tables::{build_tables, jobs_for_schedule};
    use core_pack::{ActContext, Answer, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, Version};
    use core_store::Store;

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
        let extra = crate::types::CoreVerb { decl: core_pack::VerbDecl::read(n("gate.undeclared"), n("gate.x"), n("gate.y")), run: bodies[0].run };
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
}
