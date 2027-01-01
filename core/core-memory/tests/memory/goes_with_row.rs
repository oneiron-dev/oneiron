use super::fixture::{Vault, human, page, page_kind, record};
use core_memory::*;
use core_rows::store::{RowKey, View};

fn made() -> (Vault, RowKey, RowKey, RowKey) {
    let mut v = Vault::new();
    let person = record(&mut v, 1, "a person an ask is about", "act-1/person");
    let ask = v.open_page(2, page("act-2/ask", None, vec![]));
    let other = v.open_page(3, page("act-3/other", None, vec![]));
    (v, person, entity_key(ask), entity_key(other))
}

#[test]
fn an_entity_bound_to_a_row_goes_with_its_erase_and_its_readers_are_unchanged() {
    let (mut v, person, ask, other) = made();
    let own = |kind: &core_base::register::Name| *kind == page_kind().name;
    let batch = bind_goes_with(SideRows(&v.view()), &|_| true, &own, &ask, std::slice::from_ref(&person)).expect("the bind");
    v.apply(&human(4), batch);
    assert!(bind_goes_with(SideRows(&v.view()), &|_| true, &own, &ask, std::slice::from_ref(&person)).unwrap().is_empty(), "binding again writes nothing");
    assert_eq!(sources_of(SideRows(&v.view()), &|_| true, &ask), None, "no source: who reads the ask is unchanged");
    let (deleted, _) = delete_with(&v.view(), &register(), &human(5), &person, DeleteCause::Asked).unwrap();
    assert!(!deleted.keys().contains(&ask), "a delete of the row takes nothing bound to it");
    let (statement, batch) = erase_taken(&v.view(), &human(5), &person).expect("the erase");
    assert!(statement.reach.iter().any(|r| r.key == ask && r.why == Reach::GoesWith(person.clone())));
    assert!(!statement.keys().contains(&other));
    v.apply(&human(5), batch);
    assert!(v.view().get(&ask).is_none() && v.view().get(&other).is_some());
    assert!(v.view().scan(&TABLE_GOES_WITH, &[]).is_empty(), "the bind goes with the erase");
}

fn register() -> core_base::register::Register<core_rows::store::KindDecl> {
    super::fixture::register(core_memory::kinds().into_iter().chain([page_kind()]).collect())
}
