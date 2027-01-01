use super::fixture::{Vault, card_kind, human, id, register, whole};
use super::erased_with::{PERSON, Rows, VOICEPRINT, declared, vault};
use core_base::register::{Name, Register};
use core_memory::*;
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, Row, RowKey, Shape, View};
use core_store::Snapshot;

pub(super) fn plain(key: &RowKey) -> Draft {
    Draft::of(key.clone(), key.table.clone(), whole(), &"bytes of the pack's own".to_string())
}
pub(super) fn put(v: &mut Vault, at: u64, key: &RowKey) {
    v.apply(&human(at), Batch::new().put(plain(key)));
}

pub(super) struct MadeUpView<'a>(pub &'a Snapshot, pub Vec<(RowKey, Row)>);

impl View for MadeUpView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.1.iter().find(|(made_up, _)| made_up == key).map(|(_, row)| row.clone()).or_else(|| self.0.get(key))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

pub(super) fn room() -> Place {
    Place { relationship: Axis::One(id("the room")), ..whole() }
}
pub(super) fn record_at(v: &mut Vault, place: Place, text: &str, origin: &str) -> RowKey {
    v.put(&human(10), super::fixture::stated(place, text, origin))
}
pub(super) fn card(name: &str) -> RowKey {
    RowKey::new(card_kind().table, name.as_bytes())
}
pub(super) fn card_draft(key: &RowKey) -> Draft {
    Draft::of(key.clone(), card_kind().name, room(), &"a card".to_string())
}

fn kinds_with_a_tag() -> (Register<KindDecl>, Name) {
    let tag = Name::new("tags.tag");
    let mut pet = KindDecl::new(Name::new("pets.pet"), TABLE_ENTITY, Shape::Entity { document: None });
    pet.erased_with = vec![tag.clone()];
    (register(declared().into_iter().chain([pet, KindDecl::new(tag.clone(), tag.clone(), Shape::Table)]).collect()), tag)
}
/// A machine that holds the two persons and their rows, and a tag keyed under the first person.
fn machine_with_a_tag(tag: &Name) -> (Vault, Rows, RowKey) {
    let (mut v, r) = vault();
    let tagged = RowKey::new(tag.clone(), [r.person.key.as_slice(), b"/tag"].concat());
    put(&mut v, 12, &tagged);
    (v, r, tagged)
}

#[test]
fn a_delete_mark_written_before_the_kind_was_kept_still_reads_and_every_kind_of_its_table_then_counts() {
    let (kinds, tag) = kinds_with_a_tag();
    let (mut v, r, tagged) = machine_with_a_tag(&tag);
    let (_, batch) = delete_with(&v.view(), &kinds, &human(20), &r.person, DeleteCause::Asked).expect("the delete");
    v.apply(&human(20), batch);
    assert!(matches!(mark_of(&v.view(), &r.person), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == PERSON), "the mark keeps the name of the row's kind");
    assert!(matches!(mark_of(&v.view(), &r.voiceprint), Some(Mark::Deleted { kind: Some(kind), .. }) if kind == VOICEPRINT), "and the mark of each row that went with it");
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(!statement.keys().contains(&tagged), "the kind was kept: only what it declares");

    // The same mark as it was written before the field: deleted, at 20, not by retention, no parts, and no more bytes.
    let before = vec![1u8, 20, 0, 0];
    let not_kept = Mark::Deleted { at: Moment(20), by_retention: false, parts: Vec::new(), kind: None };
    assert_eq!(core_memory::stored::bytes(&not_kept), before, "a mark with no kind is written as before the field");
    let standing = v.view().get(&mark_key_of(&r.person)).expect("the delete's mark");
    v.apply(&human(21), Batch::new().put(Draft::new(mark_key_of(&r.person), standing.kind.clone(), standing.place, before)));
    assert_eq!(mark_of(&v.view(), &r.person), Some(not_kept), "it reads, as kind not kept");
    let (statement, _) = erase_taken_with(&v.view(), &kinds, &human(30), &r.person).expect("the erase");
    assert!(statement.keys().contains(&tagged), "no kind kept: every kind of the row's table counts");
}
