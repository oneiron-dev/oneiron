use super::fixture::{
    Vault, agent, card_kind, fact_kind, human, id, page, record, sourced_claim, whole,
};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::memory::{MemoryCalls, SourcesSeen};
use core_rows::scope::{Moment, Window, level};
use core_rows::store::{Draft, RowKey, View};
use core_scope::{ScopeValue, Sight};

fn body_of(v: &Vault, key: &RowKey) -> ClaimBody {
    v.view().get(key).and_then(|row| row.read::<ClaimBody>()).expect("the claim reads")
}

fn a_proposed_claim(v: &mut Vault) -> (EntityId, ClaimId, RowKey) {
    let topic = v.open_page(10, page("act-1/topic", None, vec![]));
    let new = sourced_claim(topic, "test.prefers", "tea", Source::Inferred, Stake::Critical, "act-2/claim");
    let (claim, batch) = state_claim(&v.view(), &fact_kind(), &agent(20), new).expect("the claim is stated");
    v.apply(&agent(20), batch);
    (topic, claim, claim_key(topic, claim))
}

// Loss guarded: an agent accepts a held claim with no person ever approving it.
#[test]
fn a_body_accepts_a_proposed_claim_its_reader_is_shown_for_a_person_and_no_other() {
    let mut v = Vault::new();
    let (topic, claim, key) = a_proposed_claim(&mut v);
    assert_eq!(body_of(&v, &key).approval, ApprovalState::Proposed);
    let all = |_: &RowKey| true;
    assert_eq!(accept_claim_shown(&v.view(), &all, &fact_kind(), &agent(30), topic, claim).expect_err("an agent's accept is refused").word, core_memory::words::MODEL_OVER_PERSON, "a claim held for approval is accepted only by a person");
    assert_eq!(body_of(&v, &key).approval, ApprovalState::Proposed, "the refusal changed nothing");
    let batch = accept_claim_shown(&v.view(), &all, &fact_kind(), &human(30), topic, claim).expect("a person accepts it");
    v.apply(&human(30), batch);
    let accepted = body_of(&v, &key);
    assert!(accepted.approval == ApprovalState::Approved && accepted.believed_at(Moment(30)) && !accepted.believed_at(Moment(29)), "believed from the person's accept on");
}

#[test]
fn a_body_is_told_how_many_sources_of_its_own_row_are_shown_withheld_and_gone_and_nothing_else() {
    let mut v = Vault::new();
    let shown_source = record(&mut v, 10, "a public sighting", "act-1/1");
    let withheld = NewRecord {
        level: level::RESTRICTED,
        ..super::fixture::stated(whole(), "a restricted sighting", "act-1/2")
    };
    let withheld_source = v.put(&human(11), withheld);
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
