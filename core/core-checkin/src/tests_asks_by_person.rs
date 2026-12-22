//! Row m3-go-open-asks-read-by-person: a person's open asks read through Check-in's index of the
//! waiting asks by person ([`ASKS_BY_PERSON`], kept in memory by the store) are the asks the scan
//! of every ask kept before, at every moment as the asks change and from a snapshot taken at any
//! of them; and the rows read are the person's own asks, however many asks the vault holds.

use super::*;
use core_base::register::Name;
use core_rows::store::{Row, RowIndex, RowKey};
use std::cell::Cell;

/// A view of one snapshot that counts the rows it hands out; `by_index: false` reads as every
/// view did before the row, with no index (each ask scanned).
struct Read<'a> {
    view: &'a dyn View,
    by_index: bool,
    rows: Cell<usize>,
}

impl<'a> Read<'a> {
    fn new(view: &'a dyn View, by_index: bool) -> Read<'a> {
        Read {
            view,
            by_index,
            rows: Cell::new(0),
        }
    }
    fn counted<T>(&self, rows: Vec<T>) -> Vec<T> {
        self.rows.set(self.rows.get() + rows.len());
        rows
    }
}

impl View for Read<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.counted(self.view.get(key).into_iter().collect()).pop()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.counted(self.view.scan(table, prefix))
    }
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let rows = self.view.indexed(index, key).filter(|_| self.by_index)?;
        Some(self.counted(rows))
    }
    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

const PEOPLE: [&str; 6] = ["holder1", "holder2", "owner1", "owner2", "agent", "nobody"];

fn with_index() -> Vault {
    let mut v = Vault::new();
    v.handle.keep_index(ASKS_BY_PERSON);
    v
}

/// Each person's list at this moment, read by the index; the same as the scan of every ask reads.
fn lists_at(view: &Snapshot) -> Vec<Vec<OpenAsk>> {
    let mut lists = Vec::new();
    for name in PEOPLE {
        let who = person(name);
        assert!(
            view.indexed(&ASKS_BY_PERSON, &who.0.to_stored()).is_some(),
            "the store keeps the index"
        );
        let by_index = open_asks(&Read::new(view, true), who);
        assert_eq!(
            by_index,
            open_asks(&Read::new(view, false), who),
            "{name} at commit {}",
            view.seq()
        );
        lists.push(by_index);
    }
    lists
}

fn ids(list: &[OpenAsk]) -> Vec<(AskId, AskState, bool)> {
    list.iter().map(|a| (a.id, a.state, a.may_object)).collect()
}

fn erase_by(owner: &str) -> (Act, Asker) {
    (
        act(classes::ERASE, &[effects::ERASE], Undo::OneWay),
        Asker {
            kind: PersonKind::Human,
            ..asker(owner)
        },
    )
}

/// An Owner's erase with two Owners: the actor confirms, the other may object inside the window.
fn own_proof(v: &mut Vault, held: &str) -> AskId {
    let (a, by) = erase_by("owner1");
    let owner1 = actor("owner1", PersonKind::Human, roles::OWNER);
    let Decision::Ask(mut plan) =
        decide_for(&a, &owner1, &yes(), &mode_in(Mode::NeverAsk), None, 2)
    else {
        panic!("an Owner's erase with two Owners is held")
    };
    plan.proof.window_ms = Some(5_000);
    let none = BTreeMap::new();
    let values = LadderValues {
        spawn_parent: None,
        companion_of: None,
        seats: None,
        pays: None,
        holders: Vec::new(),
        owners: vec![person("owner1"), person("owner2")],
        affected: Vec::new(),
        candidates: &none,
    };
    let rows = ModeRows::default();
    let chain = chain_of("p1", None);
    let l = ladder(
        plan.to,
        &values,
        &a,
        &by.never_answers(),
        &rows,
        &shipped_role_defaults(),
        &chain,
        1_000,
    );
    v.open(
        &plan,
        &Act {
            held_act: id(held),
            ..a
        },
        &by,
        l,
        0,
    )
}
