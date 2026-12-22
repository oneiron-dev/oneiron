//! Which source the import Setting admits (the second reading of c-memory-9, MED 13 and MED 14; need CAL-N1): a
//! claim settles at birth only when what it is drawn from IS the admitted account, and an account kept as a plain
//! table row of the pack is a source a claim may name.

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
fn entity(v: &mut Vault, origin: &str) -> (EntityId, RowKey) {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page(origin, None, vec![])).expect("the entity");
    v.apply(&human(10), batch);
    (entity, entity_key(entity))
}
fn claim(subject: EntityId, from: &[RowKey], origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.starts_at"), value: "09:00".into(), holds: Window::ALWAYS, place: whole(), source: Source::Imported, stake: Stake::Ordinary, level: 0, written_from: from.to_vec(), origin: origin.as_bytes().to_vec() }
}
fn stated(v: &mut Vault, admits: AdmitsImport<'_>, new: NewClaim) -> Result<ApprovalState, core_base::register::Refusal> {
    let subject = new.subject;
    let vault = v.view();
    let (claim, batch) = state_claim_from_shown_admitted(&vault, SideRows(&vault), &|_: &RowKey| true, admits, &fact_kind(), &outside(20), new)?;
    v.apply(&outside(20), batch);
    Ok(v.view().get(&claim_key(subject, claim)).and_then(|row| row.read::<ClaimBody>()).expect("the claim reads").approval)
}
