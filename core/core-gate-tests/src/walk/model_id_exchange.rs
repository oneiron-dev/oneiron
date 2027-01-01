//! The short numbers a model writes in place of full ids, on two machines of one vault (row
//! home-issues-vault-ids-at-tick): the machine that made the vault gives each number at its tick, the rows it stands
//! in travel as any row does, and no other machine gives one, whatever it holds, until the home is handed to it.
//!
//! Both Gates are of this process, set up through the Gate's entries (`bench_b`). A test of what a peer may not do
//! hands the Gate the rows such a peer would send.

use super::bench::*;
use super::item_04_machines::bench_b::*;
use crate::Gate;
use crate::open::Start;
use crate::tick::TickBudget;
use core_base::fingerprint::Id;
use core_rows::store::{RowKey, View};
use std::collections::BTreeMap;
use std::fs;
use std::num::NonZeroU64;
use crate::laboratory::{copy_folder, model_ids::{LONG, NUMBER, SHORT, number, numbers}};

/// True for `prefix` and a positive number in plain ASCII decimal.
fn is_canonical(word: &str, prefix: &str) -> bool {
    let number = word.strip_prefix(prefix).unwrap_or_default();
    number.bytes().all(|b| b.is_ascii_digit()) && !number.is_empty() && !number.starts_with('0')
}

/// The thing the row at `key` is.
fn thing(gate: &Gate, key: &RowKey) -> Id {
    let row = gate.store_snapshot().get(key).expect("the row is here");
    let subject = Gate::model_subject(&gate.tables, &row.kind, key);
    subject.expect("a thing a model cites").1
}

/// The rows of the numbers on this machine, byte by byte.
fn rows_of_numbers(gate: &Gate) -> BTreeMap<RowKey, Vec<u8>> {
    numbers(gate).into_iter().map(|(key, row)| (key, row.to_stored())).collect()
}

/// Every thing and every whole place a stored row of this machine is or stands at has its number, and the numbers of
/// each prefix run from 1 to its high water, each naming one thing.
fn assert_numbered_once(gate: &Gate) {
    let view = gate.store_snapshot();
    for (key, row) in view.raw_rows() {
        if let Some((prefix, id)) = Gate::model_subject(&gate.tables, &row.kind, &key) {
            let word = number(gate, id).unwrap_or_else(|| panic!("{key:?} has no number"));
            assert!(is_canonical(&word, prefix), "{word} for {prefix}");
        }
    }
    let mut given = 0;
    for (prefix, row) in view.scan(&NUMBER, b"") {
        let prefix = String::from_utf8(prefix).expect("a prefix");
        let high: NonZeroU64 = row.read_in_form().expect("a high water");
        for n in 1..=high.get() {
            let word = format!("{prefix}{n}");
            let thing = Gate::resolve_model_id(&view, &word).is_some();
            let place = Gate::resolve_model_place(&view, &word).is_some();
            assert!(thing != place, "{word} names one thing or one place");
        }
        given += high.get() as usize;
    }
    assert_eq!(view.scan(&LONG, b"").len(), given, "no number was skipped");
    assert_eq!(
        view.scan(&SHORT, b"").len(),
        given,
        "nothing has two numbers"
    );
}

/// Ticks a machine until it rests, as a host does.
fn rest(gate: &mut Gate, from: u64, budget: TickBudget) {
    for t in from..from + 400 {
        let report = gate.tick(at(t), budget);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        if !report.more && !gate.owes_work() {
            return;
        }
    }
    panic!("the machine never comes to rest");
}

/// A store folder as it stood once, to put back later. The machine and its keys stay what they are.
struct OlderState(Folders);

impl OlderState {
    fn of(f: &Folders) -> OlderState {
        let kept = Folders::new();
        copy_folder(&f.store(), &kept.store());
        OlderState(kept)
    }

    fn put_back(&self, f: &Folders, t: u64) -> Gate {
        fs::remove_dir_all(f.store()).expect("the store is taken away");
        copy_folder(&self.0.store(), &f.store());
        opened(open_in(f, Start::OwnersKey, at(t)))
    }
}

/// The home gives a number and the peer takes it; then the home's store is put back to the state before. Gives the
/// home, the peer, the record and the number it had.
fn a_home_put_back(f: &Folders) -> (Gate, Joined, Id, String) {
    let (mut a, mut b, _) = two_machines_in_step(f);
    a.state_this_machines_keys(at(3_900))
        .unwrap_or_else(|r| panic!("A states its keys: {r}"));
    rest(&mut a, 4_000, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_100);
    drop(a);
    let older = OlderState::of(f);
    let mut a = opened(open_in(f, Start::OwnersKey, at(4_200)));
    let key = keep_record(&mut a, "kept after the older state", 4_300);
    let id = thing(&a, &key);
    rest(&mut a, 4_400, TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_500);
    let given = number(&a, id).expect("the home gave it");
    drop(a);
    let a = older.put_back(f, 5_000);
    assert_eq!(number(&a, id), None, "the older state knows nothing of it");
    (a, b, id, given)
}

/// A home whose store was put back takes its own numbers back from the peer, by its own signature on them, and goes on
/// above them.
#[test]
fn a_home_put_back_to_an_older_state_takes_its_numbers_back_from_the_peer() {
    let f = Folders::new();
    let (mut a, mut b, id, given) = a_home_put_back(&f);
    let numbers = rows_of_numbers(&b.gate);
    in_step(&mut a, &mut b.gate, 5_100);
    assert_eq!(rows_of_numbers(&a), numbers, "all of them came back");
    let next = keep_record(&mut a, "kept after the store was put back", 5_200);
    rest(&mut a, 5_300, TickBudget::default());
    in_step(&mut a, &mut b.gate, 5_400);
    assert_eq!(number(&a, id), Some(given), "it stands");
    assert!(number(&a, thing(&a, &next)).is_some());
    assert_numbered_once(&a);
    assert_eq!(rows_of_numbers(&a), rows_of_numbers(&b.gate));
}
