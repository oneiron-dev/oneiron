//! A body's plain delete TRAVELS (need ART-N5): on two paired machines of one vault, a plain row (joined by its
//! later stamp) that a body drops on one machine is gone on both; a row written again at its key after the drop
//! stands on both; and a drop on one machine against a write on the other, neither machine having seen the other's,
//! ends in ONE answer on both, by their stamps. The second order is the fault that took the first join of the plain
//! replicated delete out: its mark took a LATER write at the key away on both machines.
//!
//! The pack is `jotter`, of this file: one plain kind with no reader rule, a verb that writes a jot and one whose
//! body deletes it with a bare `Delete`, as a pack's take-back does (the artifacts pack's unpublish).

use core_grant::Reach;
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

/// Order 1, delete -> exchange: the row is gone on both machines, and no later exchange brings it back. In the
/// exchange right after a drop the other machine's copy crosses the drop on the way once and is refused by the
/// machine that dropped it (`memory.row_deleted`): `exchange_after_an_erase_with` lets that one refusal through.
#[test]
fn a_plain_row_a_body_drops_on_one_machine_is_gone_on_both_and_no_exchange_brings_it_back() {
    let (mut first, mut second) = two_machines();
    put(&mut first, "three books");
    first.exchange_with(&mut second);
    assert_eq!(on_both(&mut first, &mut second), (Some("three books".into()), Some("three books".into())), "both hold the jot");
    drop_jot(&mut first);
    first.exchange_after_an_erase_with(&mut second);
    assert_eq!(on_both(&mut first, &mut second), (None, None), "the drop travelled");
    second.exchange_with(&mut first);
    assert_eq!(on_both(&mut first, &mut second), (None, None), "and no exchange brings the jot back");
}

/// Order 2, delete -> rewrite at the same key -> exchange: the REWRITE stands on both, whether the drop reached the
/// second machine before the rewrite was made or travels with it.
#[test]
fn a_plain_row_dropped_and_written_again_at_its_key_stands_with_the_later_note_on_both_machines() {
    let (mut first, mut second) = two_machines();
    put(&mut first, "three books");
    first.exchange_with(&mut second);
    drop_jot(&mut first);
    put(&mut first, "four books");
    first.exchange_after_an_erase_with(&mut second);
    assert_eq!(on_both(&mut first, &mut second), (Some("four books".into()), Some("four books".into())), "the drop and the later write travelled together: the write stands");

    drop_jot(&mut first);
    first.exchange_after_an_erase_with(&mut second);
    assert_eq!(on_both(&mut first, &mut second), (None, None), "a second drop travels");
    put(&mut second, "five books");
    second.exchange_with(&mut first);
    assert_eq!(on_both(&mut first, &mut second), (Some("five books".into()), Some("five books".into())), "a write after the drop, on the other machine, stands on both");
}

/// Order 3, a write on the second machine while the first drops, neither having seen the other's: ONE answer on
/// both, by their stamps. In one exchange the drop's mark arrives over the second's row and the second's row
/// arrives over the mark, so both orders of arrival are met in each case.
#[test]
fn a_drop_on_one_machine_and_a_write_on_the_other_end_in_one_answer_on_both_by_their_stamps() {
    // The write first, the drop later: the drop is the later act, and the jot is gone on both.
    let (mut first, mut second) = two_machines();
    put(&mut first, "three books");
    first.exchange_with(&mut second);
    put(&mut second, "written on the second machine");
    drop_jot(&mut first);
    first.exchange_after_an_erase_with(&mut second);
    assert_eq!(on_both(&mut first, &mut second), (None, None), "the later drop stands on both: the jot is gone");

    // The drop first, the write later: the write is the later act, and it stands on both.
    let (mut first, mut second) = two_machines();
    put(&mut first, "three books");
    first.exchange_with(&mut second);
    drop_jot(&mut first);
    put(&mut second, "written on the second machine");
    first.exchange_with(&mut second);
    let later = Some("written on the second machine".to_string());
    assert_eq!(on_both(&mut first, &mut second), (later.clone(), later), "the later write stands on both");
}
