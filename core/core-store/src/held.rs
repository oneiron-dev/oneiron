//! What one moment of the store holds in memory, by holder (row m3-an-act-is-small-in-memory): the rows of each table
//! (each entry's own size in its chunk, its key, kind, body and readers), the commit of each row, the kept feed, the
//! markers, the cursors, the blobs' uses and the entries of the indexes kept in memory, each with the capacity its
//! chunks hold beyond their entries. Counted by the structures themselves, at the call; nothing is kept for it.

use crate::shared::Held;
use crate::state::{Filed, State};
use crate::{Row, RowKey};
use core_base::register::Name;
use core_rows::readers::Term;

/// The bytes a name may hold on the heap: its text's length (a name read back holds its text there; a declared one
/// holds none, and is counted the same, so the count is at most a name's text more than it holds).
fn name_heap(name: &Name) -> usize {
    name.as_str().len()
}

fn key_heap(key: &RowKey) -> usize {
    name_heap(&key.table) + key.key.capacity()
}

fn row_heap(row: &Row) -> usize {
    let readers = row.readers.as_ref().map_or(0, |r| {
        r.terms().len() * std::mem::size_of::<Term>()
            + r.terms().iter().map(|t| match t {
                Term::Named(ids) => ids.capacity() * std::mem::size_of::<core_base::fingerprint::Id>(),
                Term::Later { bytes, .. } => bytes.capacity(),
                _ => 0,
            }).sum::<usize>()
    });
    name_heap(&row.kind) + row.body.capacity() + readers
}

/// One line a holder: its name, its entries, its bytes and the spare capacity among them. The rows of each table are
/// one holder (`rows <table>`); the rest are named by their part of the moment.
pub(crate) fn census(state: &State) -> Vec<(String, Held)> {
    let mut out: Vec<(String, Held)> = state
        .rows
        .held_by_table(|k, r| key_heap(k) + row_heap(r))
        .into_iter()
        .map(|(table, held)| (format!("rows {table}"), held))
        .collect();
    let mut commits = Held::default();
    for (_, held) in state.commit_of_row.held_by_table(|k, _| key_heap(k)) {
        commits.add(held);
    }
    out.push(("commit of each row".into(), commits));
    out.push(("feed kept".into(), state.feed.held(|f| key_heap(&f.entry.key) + name_heap(&f.entry.kind))));
    out.push(("markers".into(), state.markers.held(|(w, k), m| name_heap(w) + k.capacity() + name_heap(&m.work) + m.key.capacity())));
    out.push(("cursors".into(), state.cursors.held(|k, _| k.capacity())));
    out.push(("blob uses".into(), state.blob_uses.held(|_, _| 0)));
    out.push(("blob rows".into(), state.blob_rows.held(|k, s| key_heap(k) + s.len() * 48)));
    out.push(("changed marks".into(), state.changed.held(|n, _| name_heap(n))));
    let entry = |(n, k, r): &Filed, _: &()| name_heap(n) + k.capacity() + r.capacity();
    out.push(("index entries".into(), state.filed.held(entry)));
    out
}
