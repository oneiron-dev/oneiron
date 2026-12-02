//! Which source the import Setting admits (the second reading of c-memory-9, MED 13 and MED 14; need CAL-N1): a
//! claim settles at birth only when what it is drawn from IS the admitted account, and an account kept as a plain
//! table row of the pack is a source a claim may name.

use super::body_moves::{Vault, human, id, page, page_kind, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::scope::{Moment, Window};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn account_kind(pack: &str) -> KindDecl {
    let name = Name::parse(&format!("{pack}.account")).expect("a name");
    KindDecl::new(name.clone(), name, Shape::Table)
}
fn outside(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("a pack's sync job"), class: WriterClass::Outside }, at: Moment(at) }
}
fn entity(v: &mut Vault, origin: &str) -> (EntityId, RowKey) {
    let (entity, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page(origin, None, vec![])).expect("the entity");
    v.apply(&human(10), batch);
    (entity, entity_key(entity))
}
/// An account the pack's verb keeps as a row of its own plain table, as pack-mail keeps `mail.account`.
fn account_row(v: &mut Vault, pack: &str, name: &str) -> RowKey {
    let kind = account_kind(pack);
    let key = RowKey::new(kind.table.clone(), name.as_bytes());
    v.apply(&human(11), Batch::new().put(Draft::of(key.clone(), kind.name, whole(), &name.to_string())));
    key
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

/// MED 13, the promise "the Owner's admission settles only that account's own claims": a claim that names the
/// admitted account beside a source he did not admit is drawn from more than his account, and is held, by either
/// door; a claim drawn from the admitted account alone settles.
#[test]
fn naming_an_admitted_account_beside_another_source_does_not_settle_the_claim() {
    let mut v = Vault::new();
    let (event, _) = entity(&mut v, "event-1");
    let (_, admitted) = entity(&mut v, "account-admitted");
    let (_, other) = entity(&mut v, "a page nobody admitted");
    let admits = |key: &RowKey| key == &admitted;
    assert_eq!(stated(&mut v, &admits, claim(event, &[admitted.clone(), other.clone()], "a")), Ok(ApprovalState::Proposed), "admitted beside another");
    assert_eq!(stated(&mut v, &admits, claim(event, &[other.clone(), admitted.clone()], "b")), Ok(ApprovalState::Proposed), "the same in the other order");
    assert_eq!(stated(&mut v, &admits, claim(event, &[admitted.clone()], "c")), Ok(ApprovalState::Approved), "the admitted account alone");

    let fact = fact_kind();
    let claims = vec![(&fact, claim(EntityId(id("set by the move")), &[admitted.clone(), other.clone()], "d"))];
    let vault = v.view();
    let (put, ids, batch) = put_entity_with_claims_admitted(&vault, SideRows(&vault), &|_: &RowKey| true, &|_, _| true, &admits, &page_kind(), &outside(30), page("event-2", None, vec![]), claims).expect("put");
    v.apply(&outside(30), batch);
    let approval = v.view().get(&claim_key(put, ids[0])).and_then(|row| row.read::<ClaimBody>()).expect("reads").approval;
    assert_eq!(approval, ApprovalState::Proposed, "the entity's door holds a mixed claim too");
}

/// MED 14, the door "an account kept as a plain table row of the pack": an imported claim names the pack's own
/// account row as its source and settles where the Owner admitted it; an account of another pack, and a plain row
/// written from other rows, is still no source a claim may name.
#[test]
fn an_account_kept_as_a_plain_row_of_the_pack_is_a_claims_source() {
    let mut v = Vault::new();
    let (event, _) = entity(&mut v, "event-1");
    let account = account_row(&mut v, "test", "account-1");
    let admits = |key: &RowKey| key == &account;
    assert_eq!(stated(&mut v, &admits, claim(event, &[account.clone()], "a")), Ok(ApprovalState::Approved), "the pack's own account row, admitted");
    assert_eq!(stated(&mut v, &|_: &RowKey| false, claim(event, &[account.clone()], "b")), Ok(ApprovalState::Proposed), "the same row, not admitted");

    let fact = fact_kind();
    let claims = vec![(&fact, claim(EntityId(id("set by the move")), &[account.clone()], "c"))];
    let vault = v.view();
    let (put, ids, batch) = put_entity_with_claims_admitted(&vault, SideRows(&vault), &|_: &RowKey| true, &|_, _| true, &admits, &page_kind(), &outside(30), page("event-2", None, vec![]), claims).expect("the entity's door takes it");
    v.apply(&outside(30), batch);
    let lineage = lineage_of(&v.view(), &claim_key(put, ids[0])).expect("the claim names its source");
    assert!(lineage.written_from.contains(&account), "an erase of the account finds the claim by its lineage");

    let foreign = account_row(&mut v, "other", "account-2");
    let word = |r: Result<ApprovalState, core_base::register::Refusal>| r.err().map(|refused| refused.word);
    assert_eq!(word(stated(&mut v, &|_: &RowKey| true, claim(event, &[foreign], "d"))), Some(words::SOURCE_NOT_MEMORY), "another pack's row");

    let derived = RowKey::new(account_kind("test").table, b"derived");
    let vault = v.view();
    let batch = put_table_row(&vault, SideRows(&vault), &|_: &RowKey| true, &account_kind("test").read_by(core_rows::store::ReaderRule::ReadersOfSources), &human(40), Draft::of(derived.clone(), account_kind("test").name, whole(), &"derived".to_string()), &[event_key(&v, "event-1")]).expect("a derived plain row");
    v.apply(&human(40), batch);
    assert_eq!(word(stated(&mut v, &|_: &RowKey| true, claim(event, &[derived], "e"))), Some(words::SOURCE_NOT_MEMORY), "a plain row written from other rows");
}

fn event_key(_: &Vault, origin: &str) -> RowKey {
    entity_key(entity_id(&page_kind().name, origin.as_bytes()))
}
