//! `checkin.erase_entries` shows the vault's erases, the oldest first; and who may read them by an opening is no
//! Owner anywhere else: they are not counted for the veto of an erase, and object to none.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_checkin::keys::VETO_WINDOW_MS;
use core_checkin::words::{NOT_AN_OWNER, NOT_ON_RUNG};
use core_checkin::{
    AskRow, AskState, DAY_MS, EraseEntry, Erased, Reply, erase_entry_key, read_ask, record_erase,
};
use core_decls::grant::{Holder, powers};
use core_decls::setting::Value;
use core_gate::HeldId;
use core_gate::call::read_held;
use core_gate::core_body::part_a::memory::ERASE;
use core_gate::core_body::part_b::checkin::{ANSWER, AskArgs, ERASE_ENTRIES, OBJECT};
use core_memory::shapes::KIND_RECORD;
use core_rows::scope::Moment;
use core_rows::store::RowKey;
use core_vault::log::log_place;
use laboratory::*;

fn asked(lab: &Lab, held: HeldId) -> AskRow {
    let ask = read_held(&lab.rows(), &held).unwrap().0.ask;
    read_ask(&lab.rows(), ask).unwrap().0
}

/// The Owner asks for the erase of one more record.
fn erases(lab: &mut Lab) -> HeldId {
    let row = lab.keep(OWNER, KIND_RECORD, "gone", world("notes"));
    held(lab.call_at(OWNER, ERASE, &row, world("notes"))).0
}

#[test]
fn owner_key_erase_log() {
    let mut lab = Lab::rooted();
    let mina = lab.let_in("Mina", &[powers::READ, ANSWER, OBJECT]);
    lab.open_to(&mina, &ERASE_ENTRIES);

    let table = Name::new("checkin.activity");
    let entry = |at, row: &str| EraseEntry {
        by: Holder::person(lab.owner),
        verb: ERASE,
        at: Moment(at),
        what: Erased::Row(RowKey::new(table.clone(), row.as_bytes().to_vec())),
    };
    let entries = [
        entry(900, "last"),
        entry(700, "tie"),
        entry(700, "tie too"),
        entry(100, "first"),
    ];
    let act = |entry: &EraseEntry| id(&format!("{:?}", entry.what));
    for entry in &entries {
        lab.plant(record_erase(entry, act(entry), None, log_place()));
    }
    let read: Vec<EraseEntry> = lab.read(&mina, ERASE_ENTRIES, &());
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|entry| (entry.at, erase_entry_key(act(entry)).key));
    assert_eq!(read, sorted, "of one moment, in the order of their keys");

    // one Owner: no window for a veto, and nobody else's yes
    lab.set(VETO_WINDOW_MS, Value::Int(DAY_MS));
    let held = erases(&mut lab);
    assert_eq!(asked(&lab, held).proof.window_ms, None);
    let answer = lab.answer(&mina, held, Reply::ApproveOnce);
    assert_eq!(refused(answer).word, NOT_ON_RUNG);
    // two Owners: a window, in which the other Owner objects and she does not
    let carol = lab.let_in("Carol", &[]);
    lab.make_owner(&carol);
    let held = erases(&mut lab);
    let before = asked(&lab, held);
    assert_eq!(before.proof.window_ms, Some(DAY_MS as u64));
    let object = AskArgs {
        ask: read_held(&lab.rows(), &held).unwrap().0.ask,
    };
    assert_eq!(refused(lab.call(&mina, OBJECT, &object)).word, NOT_AN_OWNER);
    assert_eq!(asked(&lab, held), before);
    done(lab.call(&carol, OBJECT, &object));
    assert_eq!(asked(&lab, held).state, AskState::HeldByObjection);
}
