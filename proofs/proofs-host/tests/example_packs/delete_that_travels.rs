//! A body's plain delete TRAVELS (need ART-N5): on two paired machines of one vault, a plain row (joined by its
//! later stamp) that a body drops on one machine is gone on both; a row written again at its key after the drop
//! stands on both; and a drop on one machine against a write on the other, neither machine having seen the other's,
//! ends in ONE answer on both, by their stamps. The second order is the fault that took the first join of the plain
//! replicated delete out: its mark took a LATER write at the key away on both machines.
//!
//! The pack is `jotter`, of this file: one plain kind with no reader rule, a verb that writes a jot and one whose
//! body deletes it with a bare `Delete`, as a pack's take-back does (the artifacts pack's unpublish).

use core_grant::Reach;
use core_machine::MachineId;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use proofs_host::{Build, Vault};

use super::home;

const PACK: Name = Name::new("jotter");
const JOT: Name = Name::new("jotter.jot");
const WRITE: Name = Name::new("jotter.write");
const DROP: Name = Name::new("jotter.drop");
const ROWS: Name = Name::new("jotter.rows");
const FORM: Name = Name::new("jotter.form");
const UNREADABLE: Name = Name::new("jotter.unreadable");
const KEY: &[u8] = b"poetry";

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(JOT, JOT, Shape::Table)];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = [WRITE, DROP].into_iter().map(|verb| VerbDecl::write(verb, FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[ROWS])).collect();
    d.words.error_words = vec![UNREADABLE];
    d
}

struct Jotter(Declaration);

impl CompiledBody for Jotter {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    /// `WRITE` puts the jot with the note handed, over the jot that stands; `DROP` reads the jot and deletes it.
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the note does not read");
        let note: String = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args).map_err(|_| unreadable())?;
        let key = RowKey::new(JOT, KEY.to_vec());
        let expected = view.get(&key).map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let batch = if name == &WRITE {
            Batch::new().expect(key.clone(), expected).put(Draft::of(key, JOT, cx.place, &note))
        } else {
            Batch::new().expect(key.clone(), expected).delete(key)
        };
        Ok(Answer { output: postcard::to_allocvec(&()).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Two machines of one vault: the second holds a full copy and the powers to write and drop the jot.
fn two_machines() -> (Vault, Vault) {
    let mut first = Vault::open(Build::default().with_pack(declaration(), Jotter(declaration())));
    first.install(&declaration());
    let mut second = first.pair_a_second_machine();
    let machine = second.this_machine();
    first.give(machine, None, &[WRITE, DROP, powers::READ], Reach::Vault);
    first.never_ask_for_reversible_work();
    first.give_a_full_copy(&mut second);
    (first, second)
}

/// The jot written by a body on this machine, with `note`; each call is later than the one before on the shared clock.
fn put(vault: &mut Vault, note: &str) {
    let answer = vault.as_this_machine(WRITE, &note.to_string(), home());
    vault.done_or_confirmed(answer, &WRITE);
}

/// The jot dropped by a body on this machine: a plain `Delete` in the body's batch.
fn drop_jot(vault: &mut Vault) {
    let answer = vault.as_this_machine(DROP, &String::new(), home());
    vault.done_or_confirmed(answer, &DROP);
}

/// The note of the jot that stands at the key on this machine, as stored.
fn jot(vault: &mut Vault) -> Option<String> {
    let rows = vault.stored_rows();
    vault.reopen();
    let key = RowKey::new(JOT, KEY.to_vec());
    rows.into_iter().find(|(k, _)| *k == key).map(|(_, row)| row.read::<String>().expect("a jot reads"))
}

fn on_both(first: &mut Vault, second: &mut Vault) -> (Option<String>, Option<String>) {
    (jot(first), jot(second))
}

/// One way only: `from` sends what its Gate says it may and `to` takes it in, so a test can choose which of two
/// crossing changes arrives first. A refusal other than the late copy of a dropped row (`memory.row_deleted`) fails.
fn one_way(from: &mut Vault, to: &mut Vault) {
    let there = MachineId(to.host().gate().machine());
    from.host().send_to(there).expect("the path in memory carries it");
    let sender = from.host();
    let received = to.host().receive_asking(&mut |_, ask| sender.piece_for(there, ask));
    let refused: Vec<_> = received.iter().flat_map(|(_, report)| &report.refused).filter(|r| r.word.as_str() != "memory.row_deleted").collect();
    assert!(refused.is_empty(), "nothing but a late copy is refused: {refused:?}");
}
