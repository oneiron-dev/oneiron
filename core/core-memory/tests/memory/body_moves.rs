use super::fixture::{Vault, human, page, whole, word};
use core_base::register::Name;
use core_memory::words as w;
use core_memory::*;
use core_rows::scope::Window;
use core_rows::store::{KindDecl, RowKey};

fn claim_kind() -> KindDecl {
    kinds().into_iter().find(|k| k.name == Name::new("memory.claim")).expect("Memory's claim kind")
}
fn claim(subject: EntityId, from: Vec<RowKey>, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.seen_at"), value: "the north pond".into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: from, origin: origin.as_bytes().to_vec() }
}
// A claim about a private entity must not confirm that entity stands or attach statements to it.
#[test]
fn a_claim_about_an_entity_its_reader_is_not_shown_is_refused() {
    let mut v = Vault::new();
    let subject = v.open_page(20, page("act-2/1", None, vec![]));
    let hidden_entity = v.open_page(21, page("act-2/2", None, vec![]));
    let hidden_key = entity_key(hidden_entity);
    let shown = move |key: &RowKey| *key != hidden_key;
    let view = v.view();
    assert_eq!(word(state_claim_from_shown(&view, &shown, &claim_kind(), &human(30), claim(hidden_entity, vec![], "act-3/3"))), w::SOURCE_NOT_SHOWN, "a claim about an entity its reader is not shown");
    assert!(state_claim_from_shown(&view, &shown, &claim_kind(), &human(31), claim(subject, vec![], "act-3/4")).is_ok(), "a claim about a shown entity is stated");
}
