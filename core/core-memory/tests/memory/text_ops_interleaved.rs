//! Need G37, the property the reading of run 3 asks for: random interleavings of the old door's edits, operations,
//! pins and erases on two machines that meet now and then. On each machine the head is the splice of the head before
//! (an edit) or the head before less exactly the erased words (an erase of an operation); a pin reads its text less
//! only the erased words; an erase of an old-door edit takes no operation out of the head unseen; the machines read
//! alike once they meet.

use super::body_moves::{Vault, human, id};
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_MARK};
use core_memory::text_ops::{read_at};
use core_memory::*;
use core_rows::document::{CharId, DocumentId, DocumentRead, OpId, Version};
use core_rows::scope::Moment;
use core_rows::store::{Batch, Draft, RowKey, View};
use proptest::prelude::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
enum Act {
    OldDoor(bool, usize, usize, String),
    Op(bool, usize, usize, String),
    Pin(bool),
    EraseOp(bool, usize),
    EraseOldDoor(bool),
    Meet,
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        3 => (any::<bool>(), 0usize..30, 0usize..5, "[a-z]{0,4}").prop_map(|(b, at, rm, s)| Act::OldDoor(b, at, rm, s)),
        3 => (any::<bool>(), 0usize..30, 0usize..5, "[A-Z]{0,4}").prop_map(|(b, at, rm, s)| Act::Op(b, at, rm, s)),
        1 => any::<bool>().prop_map(Act::Pin),
        2 => (any::<bool>(), 0usize..8).prop_map(|(b, w)| Act::EraseOp(b, w)),
        1 => any::<bool>().prop_map(Act::EraseOldDoor),
        2 => Just(Act::Meet),
    ]
}

/// One machine: its vault, its writer, the versions pinned on it with the characters they read, and the operations
/// whose erase it holds.
struct Machine {
    vault: Vault,
    writer: &'static str,
    pins: Vec<(Version, Vec<(CharId, char)>)>,
    erased: BTreeSet<OpId>,
}

impl Machine {
    fn cx(&self, at: u64) -> WriteContext {
        WriteContext { writer: Writer { id: id(self.writer), class: WriterClass::Human }, at: Moment(at) }
    }
}

fn splice(text: &str, at: usize, remove: usize, insert: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let start = at.min(chars.len());
    let end = start.saturating_add(remove).min(chars.len());
    chars[..start].iter().copied().chain(insert.chars()).chain(chars[end..].iter().copied()).collect()
}

/// The two machines meet: each takes the other's document rows and marks; where both hold a key, the row under an
/// erase's mark wins (the erase is carried, never undone).
fn meet(a: &mut Machine, b: &mut Machine, at: u64) {
    for into_b in [true, false] {
        let (src, dst) = if into_b { (&a.vault, &b.vault) } else { (&b.vault, &a.vault) };
        let (sv, dv) = (src.view(), dst.view());
        let marked = |view: &dyn View, key: &RowKey| core_memory::marks::mark_of(view, key).is_some_and(|m| m.keeps_out());
        let mut batch = Batch::new();
        for (key, row) in sv.raw_rows() {
            if key.table != TABLE_DOCUMENT && key.table != TABLE_MARK {
                continue;
            }
            let take = match dv.get(key) {
                None => true,
                Some(there) => there.body != row.body && key.table == TABLE_DOCUMENT && marked(&sv, key) && !marked(&dv, key),
            };
            if take {
                batch = batch.put(Draft { key: key.clone(), kind: row.kind.clone(), place: row.place, body: row.body.clone(), readers: None });
            }
        }
        let dst = if into_b { &mut b.vault } else { &mut a.vault };
        dst.apply(&human(at), batch);
    }
}

fn head(m: &Machine, doc: DocumentId) -> Result<DocumentRead, TestCaseError> {
    read_at(&m.vault.view(), doc, None).ok_or_else(|| TestCaseError::fail(format!("the head of {} reads", m.writer)))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]
}
