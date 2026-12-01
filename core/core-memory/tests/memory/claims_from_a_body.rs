//! What a pack's body asks of a claim that stands, and of the sources of its own row (the fan-out's needs persona
//! A1 and R1, saved-query SQ-N5, correction-record CORR-WITHHELD), at Memory's edge: each move is judged over what
//! the reader is SHOWN, and answers nothing of a row that is not.

use super::body_moves::{Vault, card_kind, human, id, page, page_kind, record, whole};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::words as w;
use core_memory::*;
use core_rows::memory::{MemoryCalls, SourcesSeen, claim_of_key};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Draft, KindDecl, RowKey, Shape, View};
use core_scope::{ScopeValue, Sight};

fn fact_kind() -> KindDecl {
    KindDecl::new(Name::new("test.fact"), core_rows::memory::TABLE_CLAIM, Shape::Claim)
}
fn agent(at: u64) -> WriteContext {
    WriteContext { writer: Writer { id: id("an agent"), class: WriterClass::Agent }, at: Moment(at) }
}
/// A topic, and a claim about it that waits for approval: an agent's, with something critical hanging on it.
fn a_proposed_claim(v: &mut Vault) -> (EntityId, ClaimId, RowKey) {
    let (topic, batch) = put_entity_with_document(&v.view(), &|_: &RowKey| true, &page_kind(), &human(10), page("act-1/topic", None, vec![])).expect("the topic");
    v.apply(&human(10), batch);
    let new = NewClaim { subject: topic, predicate: Name::new("test.prefers"), value: "tea".into(), holds: Window::ALWAYS, place: whole(), source: Source::Inferred, stake: Stake::Critical, level: 0, written_from: vec![], origin: b"act-2/claim".to_vec() };
    let (claim, batch) = state_claim(&v.view(), &fact_kind(), &agent(20), new).expect("the claim is stated");
    v.apply(&agent(20), batch);
    (topic, claim, claim_key(topic, claim))
}
fn body_of(v: &Vault, key: &RowKey) -> ClaimBody {
    v.view().get(key).and_then(|row| row.read::<ClaimBody>()).expect("the claim reads")
}

/// The promise "a proposed claim shows only after a person's accept": a body accepts a claim its reader is shown,
/// for a person; the claim is believed from the accept. A claim the reader is not shown, and one that is not there,
/// answer one word and change nothing; an agent's accept is refused.
#[test]
fn a_body_accepts_a_proposed_claim_its_reader_is_shown_for_a_person_and_no_other() {
    let mut v = Vault::new();
    let (topic, claim, key) = a_proposed_claim(&mut v);
    assert_eq!(body_of(&v, &key).approval, ApprovalState::Proposed);
    let (all, none) = (|_: &RowKey| true, |_: &RowKey| false);

    let refused = |r: Result<core_rows::store::Batch, core_base::register::Refusal>| r.expect_err("the accept is refused").word;
    assert_eq!(refused(accept_claim_shown(&v.view(), &none, &fact_kind(), &human(30), topic, claim)), w::NOT_SHOWN, "a claim the reader is not shown");
    assert_eq!(refused(accept_claim_shown(&v.view(), &none, &fact_kind(), &human(30), topic, ClaimId::of(&[b"no such claim"]))), w::NOT_SHOWN, "and one that is not there: the same word");
    assert_eq!(refused(accept_claim_shown(&v.view(), &all, &fact_kind(), &agent(30), topic, claim)), w::MODEL_OVER_PERSON, "a claim held for a person's look is not accepted by an agent");
    assert_eq!(refused(accept_claim_shown(&v.view(), &all, &page_kind(), &human(30), topic, claim)), w::WRONG_SHAPE, "nor as a claim of another kind");
    assert_eq!(body_of(&v, &key).approval, ApprovalState::Proposed, "no refusal changed it");

    let batch = accept_claim_shown(&v.view(), &all, &fact_kind(), &human(30), topic, claim).expect("a person accepts it");
    v.apply(&human(30), batch);
    let accepted = body_of(&v, &key);
    assert!(accepted.approval == ApprovalState::Approved && accepted.believed_at(Moment(30)) && !accepted.believed_at(Moment(29)), "believed from the accept on");
    assert_eq!((accepted.value.as_str(), accepted.writer.class), ("tea", WriterClass::Agent), "its words and its writer are as they were");
}

/// The promise "after a retract the observed value stands": a body withdraws a believed claim by its key; the
/// claim is closed and stays as history. A claim the reader is not shown and a key that is no claim's answer one
/// word and change nothing.
#[test]
fn a_body_withdraws_a_believed_claim_by_its_key_when_its_reader_is_shown_it() {
    let mut v = Vault::new();
    let (topic, claim, key) = a_proposed_claim(&mut v);
    let (all, none) = (|_: &RowKey| true, |_: &RowKey| false);
    let batch = accept_claim_shown(&v.view(), &all, &fact_kind(), &human(30), topic, claim).expect("accepted");
    v.apply(&human(30), batch);
    assert_eq!(claim_of_key(&key), Some((topic, claim)));

    let refused = |r: Result<core_rows::store::Batch, core_base::register::Refusal>| r.expect_err("the withdrawal is refused").word;
    assert_eq!(refused(withdraw_claim_shown(&v.view(), &none, &human(40), &key)), w::NOT_SHOWN, "a claim the reader is not shown");
    assert_eq!(refused(withdraw_claim_shown(&v.view(), &all, &human(40), &entity_key(topic))), w::NOT_SHOWN, "a key that is no claim's: the same word");
    assert_eq!(body_of(&v, &key).belief, BeliefState::Believed);

    let batch = withdraw_claim_shown(&v.view(), &all, &human(40), &key).expect("the claim is withdrawn");
    v.apply(&human(40), batch);
    let withdrawn = body_of(&v, &key);
    assert!(withdrawn.belief == BeliefState::Withdrawn && withdrawn.believed_at(Moment(35)) && !withdrawn.believed_at(Moment(40)), "closed at the withdrawal, and kept as history");
}

/// The promise "a body tells evidence that is out of its reader's reach from evidence that is no more": a card
/// names three records as its sources. Its reader is shown one; one sits at a higher band; one is deleted. The
/// door answers three counts for the pack's own row, and nothing for a row of another pack or a row with no source.
#[test]
fn a_body_is_told_how_many_sources_of_its_own_row_are_shown_withheld_and_gone_and_nothing_else() {
    let mut v = Vault::new();
    let shown_source = record(&mut v, 10, "a public sighting", "act-1/1");
    let restricted = NewRecord { place: whole(), text: "a restricted sighting".into(), fields: Default::default(), source: Source::UserStated, level: level::RESTRICTED, written_from: vec![], origin: b"act-1/2".to_vec() };
    let (rid, batch) = put_record(&v.view(), &super::body_moves::record_kind(), &human(11), restricted).expect("the restricted record");
    v.apply(&human(11), batch);
    let withheld_source = record_key(rid);
    let gone_source = record(&mut v, 12, "a sighting that is deleted later", "act-1/3");
    let all = |_: &RowKey| true;
    let card = RowKey::new(card_kind().table, &b"card-of-three"[..]);
    let draft = |key: &RowKey| Draft::of(key.clone(), card_kind().name, whole(), &"a card".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(20), draft(&card), &[shown_source.clone(), withheld_source.clone(), gone_source.clone()]).expect("the card");
    v.apply(&human(20), batch);
    let bare = RowKey::new(card_kind().table, &b"card-of-nothing"[..]);
    v.apply(&human(21), core_rows::store::Batch::new().put(draft(&bare)));
    // A card of the same kind at a place the reader does not reach, made from the shown record.
    let far = RowKey::new(card_kind().table, &b"card-kept-elsewhere"[..]);
    let far_draft = Draft::of(far.clone(), card_kind().name, core_rows::scope::Place::whole_world(id("another world")), &"a card".to_string());
    let batch = put_table_row(&v.view(), SideRows(&v.view()), &all, &card_kind(), &human(22), far_draft, &[shown_source.clone()]).expect("the card elsewhere");
    v.apply(&human(22), batch);
    let deleted = delete(&v.view(), &human(30), &gone_source, DeleteCause::Asked).expect("the third source is deleted");
    v.apply(&human(30), deleted);

    let view = v.view();
    // A reader of the home world up to the band a plain row is judged at: the restricted record is above it.
    let reader = ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::UNSTAMPED }] };
    let door = |pack: &'static str| ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(reader.clone()), SideRows(&view), Name::new(pack));
    assert_eq!(door("test").sources_seen(&view, &card), Some(SourcesSeen { shown: 1, withheld: 1, gone: 1 }), "one shown, one standing above the reader's band, one deleted");
    assert_eq!(door("test").sources_seen(&view, &bare), None, "a row that names no source");
    assert_eq!(door("test").sources_seen(&view, &RowKey::new(card_kind().table, &b"no such card"[..])), None, "a key where nothing stands");
    assert_eq!(door("test").sources_seen(&view, &far), None, "a row that sits where the reader does not reach answers as no row, whatever its sources");
    let below = ScopeValue { sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor: level::PRIVATE }], ..reader.clone() };
    assert_eq!(ScopedMemory::for_reader_with_side_rows(ReaderScope::sealed(below), SideRows(&view), Name::new("test")).sources_seen(&view, &card), None, "nor a row above the reader's own band");
    assert_eq!(door("another").sources_seen(&view, &card), None, "a row of another pack's kind is not answered for");
    assert_eq!(door("test").sources_seen(&view, &withheld_source), None, "nor a row of Memory's own, shown or not");
    assert_eq!(ScopedMemory::for_reader(ReaderScope::sealed(reader.clone())).sources_seen(&view, &card), None, "a door with no side rows answers nothing");
}
