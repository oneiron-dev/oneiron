//! Need G37, the property the reading of run 3 asks for: random interleavings of the old door's edits, operations,
//! pins and erases on two machines that meet now and then. On each machine the head is the splice of the head before
//! (an edit) or the head before less exactly the erased words (an erase of an operation); a pin reads its text less
//! only the erased words; an erase of an old-door edit takes no operation out of the head unseen; the machines read
//! alike once they meet.

use super::body_moves::{Vault, human, id, page_kind};
use super::text_ops::{a_page, replace};
use core_memory::shapes::{TABLE_DOCUMENT, TABLE_MARK};
use core_memory::text_ops::{KIND_DOCUMENT_OP, OpRow, op_key, read_at};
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

fn chars_of(r: &DocumentRead) -> Vec<(CharId, char)> {
    r.places.iter().copied().zip(r.text.chars()).collect()
}

fn text_without(chars: &[(CharId, char)], erased: &BTreeSet<OpId>) -> String {
    chars.iter().filter(|(place, _)| !erased.contains(&place.op)).map(|(_, c)| *c).collect()
}

fn splice(text: &str, at: usize, remove: usize, insert: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let start = at.min(chars.len());
    let end = start.saturating_add(remove).min(chars.len());
    chars[..start].iter().copied().chain(insert.chars()).chain(chars[end..].iter().copied()).collect()
}

/// The ids of the old door's edit keys of a document on a machine (each the `op` of its characters' places).
fn link_ids(v: &Vault, entity: EntityId) -> BTreeSet<OpId> {
    let keys = v.view().scan(&TABLE_DOCUMENT, &entity.0.to_stored()).into_iter().map(|(k, _)| k);
    keys.filter(|k| core_memory::keys::document_key_parts(&RowKey::new(TABLE_DOCUMENT, k.clone())).is_some()).map(|k| OpId::of(&[b"legacy", &k])).collect()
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

/// The erase of one operation as an erase that keeps the places of the characters after it leaves it: begun, its
/// row rewritten emptied (see `text_ops::empty_the_operation`).
fn erase_op(v: &mut Vault, entity: EntityId, op: OpId, at: u64) {
    let key = op_key(entity, op);
    let row = v.view().get(&key).expect("the operation's row");
    let mut body: OpRow = row.read().expect("an operation");
    body.op.emptied = body.op.insert.chars().count() as u32;
    body.op.insert.clear();
    let (_, begun) = erase_begin(&v.view(), &human(at), &key).expect("the erase begins");
    v.apply(&human(at), begun);
    v.apply(&human(at), Batch::new().put(core_memory::stored::draft(key, KIND_DOCUMENT_OP, row.place, &body)));
}

fn head(m: &Machine, doc: DocumentId) -> Result<DocumentRead, TestCaseError> {
    read_at(&m.vault.view(), doc, None).ok_or_else(|| TestCaseError::fail(format!("the head of {} reads", m.writer)))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 96, ..ProptestConfig::default() })]
    #[test]
    fn edits_operations_pins_and_erases_on_two_machines_keep_every_promise(acts in prop::collection::vec(act(), 1..14)) {
        let mut a = Machine { vault: Vault::new(), writer: "alder", pins: Vec::new(), erased: BTreeSet::new() };
        let mut b = Machine { vault: Vault::new(), writer: "birch", pins: Vec::new(), erased: BTreeSet::new() };
        let doc = a_page(&mut a.vault, "act-1/page", "the heron stands");
        prop_assert_eq!(a_page(&mut b.vault, "act-1/page", "the heron stands"), doc);
        for (step, act) in acts.into_iter().enumerate() {
            let at = 20 + 2 * step as u64;
            match act {
                Act::OldDoor(on_b, offset, remove, insert) => {
                    let m = if on_b { &mut b } else { &mut a };
                    let before = head(m, doc)?.text;
                    let change = DocumentChange { offset, remove, insert: insert.clone(), source: Source::UserStated, written_from: vec![] };
                    let batch = edit_document(&m.vault.view(), &page_kind(), &m.cx(at), doc.entity, change).expect("the old door's edit");
                    m.vault.apply(&m.cx(at), batch);
                    prop_assert_eq!(head(m, doc)?.text, splice(&before, offset, remove, &insert), "the old door's edit is the splice of the head");
                }
                Act::Op(on_b, offset, remove, insert) => {
                    let m = if on_b { &mut b } else { &mut a };
                    let r = head(m, doc)?;
                    let n = r.text.chars().count();
                    let (from, to) = (offset.min(n), offset.min(n).saturating_add(remove).min(n));
                    let (_, batch) = edit_text(&m.vault.view(), &page_kind(), &m.cx(at), doc, &r.version, vec![replace(&r, from, to, &insert)], Source::UserStated, &[]).expect("the operation");
                    m.vault.apply(&m.cx(at), batch);
                    prop_assert_eq!(head(m, doc)?.text, splice(&r.text, from, to - from, &insert), "an operation is the splice of the head");
                }
                Act::Pin(on_b) => {
                    let m = if on_b { &mut b } else { &mut a };
                    let r = head(m, doc)?;
                    m.pins.push((r.version.clone(), chars_of(&r)));
                }
                Act::EraseOp(on_b, which) => {
                    let m = if on_b { &mut b } else { &mut a };
                    let links = link_ids(&m.vault, doc.entity);
                    let before = head(m, doc)?;
                    let ops: Vec<OpId> = before.places.iter().map(|p| p.op).filter(|op| !links.contains(op)).collect::<BTreeSet<_>>().into_iter().collect();
                    if ops.is_empty() {
                        continue;
                    }
                    let gone = ops[which % ops.len()];
                    erase_op(&mut m.vault, doc.entity, gone, at);
                    m.erased.insert(gone);
                    let after = head(m, doc)?;
                    prop_assert_eq!(&after.text, &text_without(&chars_of(&before), &m.erased), "an erase removes exactly the erased words");
                    prop_assert!(after.waiting == before.waiting && after.skipped == before.skipped, "nothing else leaves the head");
                }
                Act::EraseOldDoor(on_b) => {
                    let m = if on_b { &mut b } else { &mut a };
                    let view = m.vault.view();
                    let standing: Vec<RowKey> = view.scan(&TABLE_DOCUMENT, &doc.entity.0.to_stored()).into_iter().map(|(k, _)| RowKey::new(TABLE_DOCUMENT, k)).filter(|k| core_memory::keys::document_key_parts(k).is_some() && view.get(k).is_some_and(|r| !r.body.is_empty())).collect();
                    let Some(key) = standing.last().cloned() else { continue };
                    let link = OpId::of(&[b"legacy", &key.key]);
                    let before = head(m, doc)?;
                    let (_, begun) = erase_begin(&view, &human(at), &key).expect("the erase begins");
                    m.vault.apply(&human(at), begun);
                    let after = head(m, doc)?;
                    prop_assert!(after.waiting.is_empty(), "no operation waits for an erased edit");
                    prop_assert!(after.places.iter().all(|p| p.op != link), "no word of the erased edit shows");
                    let links = link_ids(&m.vault, doc.entity);
                    let kept: BTreeSet<CharId> = after.places.iter().copied().collect();
                    let lost: Vec<&CharId> = before.places.iter().filter(|p| !links.contains(&p.op) && !after.skipped.contains(&p.op) && !kept.contains(p)).collect();
                    prop_assert!(lost.is_empty(), "an operation's words leave the head only when it is named skipped: {:?}", lost);
                    // An old-door edit holds no places once its row is emptied: the pins that hold it read another base.
                    m.erased.insert(link);
                    m.pins.clear();
                }
                Act::Meet => {
                    meet(&mut a, &mut b, at);
                    let both: BTreeSet<OpId> = a.erased.union(&b.erased).copied().collect();
                    for m in [&mut a, &mut b] {
                        // An old-door edit's erase keeps no places: the pins of a machine it reaches read another base.
                        if both.difference(&m.erased).any(|op| link_ids(&m.vault, doc.entity).contains(op)) {
                            m.pins.clear();
                        }
                        m.erased = both.clone();
                    }
                    let (ra, rb) = (head(&a, doc)?, head(&b, doc)?);
                    prop_assert_eq!(&ra, &rb, "the machines read alike once they meet");
                }
            }
            for m in [&a, &b] {
                for (version, chars) in &m.pins {
                    let now = read_at(&m.vault.view(), doc, Some(version)).map(|r| r.text);
                    prop_assert_eq!(now, Some(text_without(chars, &m.erased)), "a pin reads its text less only the erased words");
                }
            }
        }
    }
}
