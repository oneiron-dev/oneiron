//! A restored home accepts its own numbers back from a full peer and continues above them.

use crate::Gate;
use crate::laboratory::model_ids::{
    LONG, NUMBER, SHORT, home_and_computer, in_step, number, numbers, restore_home, save_home,
};
use crate::laboratory::{Lab, OWNER, world};
use core_base::fingerprint::Id;
use core_memory::shapes::KIND_RECORD;
use core_rows::store::{RowKey, View};
use std::collections::BTreeMap;
use std::num::NonZeroU64;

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
    numbers(gate)
        .into_iter()
        .map(|(key, row)| (key, row.to_stored()))
        .collect()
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

fn rest(home: &mut Lab) {
    for _ in 0..400 {
        if !home.tick_ok().more && !home.gate.owes_work() {
            return;
        }
    }
    panic!("the machine never comes to rest");
}

#[test]
fn a_home_put_back_to_an_older_state_takes_its_numbers_back_from_the_peer() {
    let (mut home, mut peer) = home_and_computer();
    in_step(&mut home, &mut peer);
    let now = home.next();
    home.gate.state_this_machines_keys(now).unwrap();
    rest(&mut home);
    in_step(&mut home, &mut peer);
    let (mut home, older) = save_home(home);
    let place = world("home world");
    let first = home.keep(OWNER, KIND_RECORD, "after snapshot", place);
    let id = thing(&home.gate, &first);
    rest(&mut home);
    in_step(&mut home, &mut peer);
    let given = number(&home.gate, id).unwrap();
    let previous = rows_of_numbers(&peer);

    let mut home = restore_home(home, &older);
    assert_eq!(number(&home.gate, id), None);
    in_step(&mut home, &mut peer);
    assert_eq!(
        rows_of_numbers(&home.gate),
        previous,
        "all of them came back"
    );
    let next = home.keep(OWNER, KIND_RECORD, "after rollback", place);
    rest(&mut home);
    in_step(&mut home, &mut peer);
    assert_eq!(number(&home.gate, id), Some(given));
    assert!(number(&home.gate, thing(&home.gate, &next)).is_some());
    assert_numbered_once(&home.gate);
    assert_eq!(rows_of_numbers(&home.gate), rows_of_numbers(&peer));
}
