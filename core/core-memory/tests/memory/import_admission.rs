//! The import Setting (the design, chapter on sources, "The laws": "Imported claims are proposed by default ...; a
//! Setting of the import lets them land settled"; the Owner's ruling of 2 Dec 2026 on a connected calendar; need
//! CAL-N1): a claim labelled imported that names a connected account the Owner admitted lands settled at birth;
//! everything else lands as the design has it.

use super::body_moves::{Vault, human, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::scope::{Moment, Window};
use core_rows::store::{KindDecl, RowKey, Shape, View};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn outside(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("a pack's sync job"), class: WriterClass::Outside }, at: Moment(at) }
}
fn put(v: &mut Vault, origin: &str) -> (EntityId, RowKey) {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page(origin, None, vec![])).expect("the entity");
    v.apply(&human(10), batch);
    (entity, entity_key(entity))
}
fn claim(subject: EntityId, value: &str, source: Source, stake: Stake, from: &RowKey, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.starts_at"), value: value.into(), holds: Window::ALWAYS, place: whole(), source, stake, level: 0, written_from: vec![from.clone()], origin: origin.as_bytes().to_vec() }
}
fn approval(v: &Vault, subject: EntityId, id: ClaimId) -> ApprovalState {
    v.view().get(&claim_key(subject, id)).and_then(|row| row.read::<ClaimBody>()).expect("the claim reads").approval
}
