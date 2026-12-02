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

/// The promise of the ruling: once the Owner admitted an account, its ordinary imported claims land settled, with
/// no OK per claim; an account he did not admit, a critical claim, a tool's output and a claim that disagrees with
/// a person's word land proposed, as the design has them.
#[test]
fn an_admitted_accounts_ordinary_imported_claim_lands_settled_and_nothing_else_does() {
    let mut v = Vault::new();
    let (event, _) = put(&mut v, "event-1");
    let (_, admitted) = put(&mut v, "account-admitted");
    let (_, other) = put(&mut v, "account-not-admitted");
    let admits = |key: &RowKey| key == &admitted;
    let all = |_: &RowKey| true;
    let stated = |v: &mut Vault, new: NewClaim| {
        let (claim, batch) = state_claim_from_shown_admitted(&v.view(), SideRows(&v.view()), &all, &admits, &fact_kind(), &outside(20), new).expect("stated");
        v.apply(&outside(20), batch);
        approval(v, event, claim)
    };
    assert_eq!(stated(&mut v, claim(event, "09:00", Source::Imported, Stake::Ordinary, &admitted, "a")), ApprovalState::Approved, "settled at birth");
    assert_eq!(stated(&mut v, claim(event, "09:00", Source::Imported, Stake::Ordinary, &other, "b")), ApprovalState::Proposed, "an account not admitted");
    assert_eq!(stated(&mut v, claim(event, "09:00", Source::Imported, Stake::Critical, &admitted, "c")), ApprovalState::Proposed, "a critical claim");
    assert_eq!(stated(&mut v, claim(event, "09:00", Source::ToolOutput, Stake::Ordinary, &admitted, "d")), ApprovalState::Proposed, "a tool's output");

    let person = claim(event, "10:00", Source::UserStated, Stake::Ordinary, &admitted, "e");
    let (_, batch) = state_claim(&v.view(), &fact_kind(), &human(30), person).expect("a person's word");
    v.apply(&human(30), batch);
    let (claim_id, batch) = state_claim_from_shown_admitted(&v.view(), SideRows(&v.view()), &all, &admits, &fact_kind(), &outside(40), claim(event, "11:00", Source::Imported, Stake::Ordinary, &admitted, "f")).expect("stated");
    v.apply(&outside(40), batch);
    assert_eq!(approval(&v, event, claim_id), ApprovalState::Proposed, "it waits beside the person's word it disagrees with");

    let (claim_id, batch) = state_claim_from_shown(&v.view(), &all, &fact_kind(), &outside(50), claim(event, "09:00", Source::Imported, Stake::Ordinary, &admitted, "g")).expect("stated");
    v.apply(&outside(50), batch);
    assert_eq!(approval(&v, event, claim_id), ApprovalState::Proposed, "the move without the Setting admits no account");
}

/// The door of an entity put with its claims (a calendar's event and its facts in one batch): the same admission
/// settles them, and a source the reader is not shown refuses the whole move, admitted or not.
#[test]
fn an_entity_put_with_imported_claims_from_an_admitted_account_lands_them_settled() {
    let mut v = Vault::new();
    let (_, account) = put(&mut v, "account-admitted");
    let admits = |key: &RowKey| key == &account;
    let fact = fact_kind();
    let shown = |_: &RowKey| true;
    let claims = vec![(&fact, claim(EntityId(id("set by the move")), "09:00", Source::Imported, Stake::Ordinary, &account, "a"))];
    let (event, ids, batch) = put_entity_with_claims_admitted(&v.view(), SideRows(&v.view()), &shown, &|_, _| true, &admits, &page_kind(), &outside(20), page("event-2", None, vec![]), claims).expect("put");
    v.apply(&outside(20), batch);
    assert_eq!(approval(&v, event, ids[0]), ApprovalState::Approved);

    let unseen = |key: &RowKey| key != &account;
    let claims = vec![(&fact, claim(EntityId(id("set by the move")), "09:00", Source::Imported, Stake::Ordinary, &account, "b"))];
    let refused = put_entity_with_claims_admitted(&v.view(), SideRows(&v.view()), &unseen, &|_, _| true, &admits, &page_kind(), &outside(30), page("event-3", None, vec![]), claims);
    assert_eq!(refused.expect_err("refused").word, words::SOURCE_NOT_SHOWN, "an admitted account the reader is not shown settles nothing");
}
