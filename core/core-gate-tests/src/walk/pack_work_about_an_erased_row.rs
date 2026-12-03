//! Need MQ-N2 through the entries of a rooted vault: a pack's open work about a row is ENDED by that row's erase,
//! in the erase's own commit, and its entry is never handed the work's key or bytes. The pack `kiln` shapes a pot
//! (a row of its own plain table) and enqueues the pot's firing about it; the firing's entry writes a line of ash.
//! Nothing here writes a row or ends work by hand: the Owner erases through `memory.erase` and his own confirm, and
//! an erase made on another machine arrives as the Gate lands what a peer sends (`plan.arrived`).

use super::bench::*;
use crate::open::Start;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use core_rows::store::{Batch, Draft, KindDecl, Op, RowKey, Shape, View, Want};
use std::sync::Arc;

const KILN: Name = Name::new("kiln");
const POT: Name = Name::new("kiln.pot");
const ASH: Name = Name::new("kiln.ash");
const SHAPE: Name = Name::new("kiln.shape");
const FIRE: Name = Name::new("kiln.fire");
const FORM: Name = Name::new("kiln.form");
const KEEP: Name = Name::new("kiln.keep");

fn kiln() -> Declaration {
    let mut d = Declaration::new(KILN, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds = [POT, ASH].into_iter().map(|kind| KindDecl::new(kind.clone(), kind, Shape::Table)).collect();
    d.effects = vec![EffectDecl { name: KEEP, guarded: false }];
    d.verbs = vec![VerbDecl::write(SHAPE, FORM, FORM, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SHAPE }, &[KEEP])];
    // The entry of the kind of work: the verb of the kind's name, which only the core calls.
    let entry = VerbDecl::write(FIRE, FORM, FORM, core_checkin::classes::STANDING_GRANT_WORK, Undo::Unstated, &[KEEP]);
    d.grant_asked.powers.insert(powers::WORK);
    d.grant_asked.powers.insert(entry.power.clone());
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..entry });
    d.work = vec![WorkDecl::new(FIRE)];
    d
}

fn pot(name: &str) -> RowKey {
    RowKey::new(POT, name.as_bytes().to_vec())
}

struct KilnBody;

impl CompiledBody for KilnBody {
    fn pin(&self) -> Pin {
        kiln().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &SHAPE {
            let bad = || Refusal::new(Name::new("kiln.bad_input"), "no pot named");
            let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
            let named: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            let batch = Batch::new().put(Draft::of(pot(&named), POT, cx.place, &"a pot to fire"));
            return Ok(Answer { batch, ..Answer::default() }.enqueuing_about(FIRE, named.as_bytes(), b"glaze".to_vec(), pot(&named)));
        }
        let handed = WorkTry::read(input)?;
        let line = format!("{} fired with {}", String::from_utf8_lossy(&handed.key), String::from_utf8_lossy(&handed.bytes));
        Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(ASH, handed.key.clone()), ASH, cx.place, &line)), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn ash(gate: &crate::Gate) -> Vec<String> {
    gate.store.snapshot().scan(&ASH, b"").into_iter().filter_map(|(_, row)| row.read::<String>()).collect()
}

fn queued(gate: &crate::Gate) -> usize {
    core_run::pack_work_queued(&gate.store.snapshot()).len()
}

/// The Owner's vault with the kiln installed and in force, and a pot shaped at 4,000 whose firing is queued.
fn a_pot_whose_firing_is_queued(f: &Folders) -> crate::Gate {
    let mut gate = opened(open_with(f, Start::OwnersKey, at(1_000), |a| {
        a.compiled = vec![kiln()];
        a.bodies = vec![Arc::new(KilnBody)];
    }));
    let me = owner(&gate);
    done(call_raw(&mut gate, me, "install kiln", "pack.install", kiln().encode(), vault_place(), at(3_300)));
    tick_quiet(&mut gate, 3_400, 8);
    done(call(&mut gate, me, "shape", "kiln.shape", &"vase".to_string(), home(), at(4_000)));
    assert_eq!(queued(&gate), 1, "the firing is queued, about the pot");
    gate
}

/// The erase's own commit ends the open work about the erased row: its queued row (which holds the work's key and
/// bytes) leaves in that commit, the work is over as cancelled, and no later tick hands its entry anything.
#[test]
fn mq_n2_the_erase_of_a_row_ends_open_work_about_it_and_its_entry_never_runs() {
    let f = Folders::new();
    let mut gate = a_pot_whose_firing_is_queued(&f);
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase", "memory.erase", &pot("vase"), home(), at(4_100)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(4_200));
    assert!(gate.store.snapshot().get(&pot("vase")).is_none(), "the pot is erased");
    assert_eq!(queued(&gate), 0, "the erase's own commit took the queued row with the work's key and bytes");
    tick_quiet(&mut gate, 4_300, 8);
    tick_quiet(&mut gate, 900_000, 8);
    assert!(ash(&gate).is_empty(), "the entry of work about an erased row ran: {:?}", ash(&gate));
}

/// The door's other side: work about a row that is NOT erased runs as before.
#[test]
fn mq_n2_work_about_a_row_that_stands_runs_once() {
    let f = Folders::new();
    let mut gate = a_pot_whose_firing_is_queued(&f);
    tick_quiet(&mut gate, 4_300, 8);
    assert_eq!((ash(&gate), queued(&gate)), (vec!["vase fired with glaze".to_string()], 0));
}

/// The erase made on ANOTHER machine of the vault (c-memory-13b's HIGH): Memory's erase of the pot, as that machine
/// made it, arrives at the machine that runs the work and lands through the commit door as a peer's rows land
/// (`gate.receive`, `ReceiptEnd::Received`). That landing ends the open work about the pot; its entry never runs.
#[test]
fn mq_n2_an_erase_that_arrives_from_another_machine_ends_open_work_about_the_row() {
    let f = Folders::new();
    let mut gate = a_pot_whose_firing_is_queued(&f);
    let peer = id("another machine of the vault");
    let stamp = core_rows::store::Stamp { who: peer, when: core_rows::scope::Moment(4_100), basis: peer, machine: peer };
    let cx = core_rows::memory::WriteContext { writer: core_rows::memory::Writer { id: peer, class: core_rows::memory::WriterClass::Human }, at: stamp.when };
    let (_, erase) = core_memory::erase_taken_with(&gate.store.snapshot(), &gate.tables.kinds, &cx, &pot("vase")).expect("Memory's erase of the pot");
    let arrived: Vec<Op> = erase.wants.into_iter().filter_map(|want| match want {
        Want::Put(draft) => {
            let (key, row) = draft.stamped(&stamp);
            Some(Op::Put { key, row })
        },
        Want::Delete(key) => Some(Op::Delete { key }),
        Want::Owe { .. } => None,
    }).collect();
    let sender = core_decls::grant::Holder::machine(peer);
    let header = crate::types::ActHeader { call: crate::types::CallId(id("the erase arrives")), verb: crate::receive::VERB_RECEIVE, actor: sender, for_whom: sender, place: core_vault::log::log_place(), under: Vec::new(), origin: crate::types::Origin::Host, proved: None };
    let plan = crate::types::CommitPlan { header, end: crate::types::ReceiptEnd::Received, word: None, batch: Batch::new(), arrived, acts: Vec::new(), clear: Vec::new(), keep_answer: None };
    crate::commit::commit_at(&mut gate, plan, at(4_200)).unwrap_or_else(|r| panic!("the arrival lands: {r}"));
    assert!(gate.store.snapshot().get(&pot("vase")).is_none(), "the pot is erased here too");
    assert_eq!(queued(&gate), 0, "the landing of the arriving erase took the queued row with the work's key and bytes");
    tick_quiet(&mut gate, 4_300, 8);
    assert!(ash(&gate).is_empty(), "the entry of work about a row erased elsewhere ran: {:?}", ash(&gate));
}
