use super::fixture::{Vault, id, stated, whole};
use super::held_rows::person;
use super::rosters::owner;
use core_memory::*;
use core_rows::scope::{Moment, Place, Window, level};
use core_scope::reader::{Proved, reader_scope};
use core_scope::{ScopeValue, Sight};

fn member(name: &str) -> ScopeValue {
    reader_scope(id(name), Moment(1000), Proved::Sights(&[Sight { place: whole(), window: Window::ALWAYS, floor: level::SEALED }]))
}
#[test]
fn a_person_reads_their_own_sealed_row_and_no_other_member_does() {
    let mut v = Vault::new();
    let note = NewRecord {
        level: level::SEALED,
        ..stated(whole(), "what ann copied", "act-10/1")
    };
    let sealed = v.put(&person("ann", 10), note);
    let view = v.view();
    let (ann, bo) = (member("ann"), member("bo"));
    let owner = owner();
    assert!(read_row(&view, &ann, &sealed).is_none() && read_row(&view, &bo, &sealed).is_none(), "by the plain read a sealed row is the Owner's alone, as before");
    assert!(read_row(&view, &owner, &sealed).is_some() && read_row_by_one_reader(&view, &owner, &sealed).is_some(), "the Owner opens it");
    assert!(read_row_by_one_reader(&view, &ann, &sealed).is_some(), "ann reads back the row she wrote at the sealed band");
    assert!(read_row_by_one_reader(&view, &bo, &sealed).is_none(), "bo, who reaches the same place at the same band, does not");

    // Being the writer is not enough: the person must still reach the row's place and moment.
    let elsewhere = ScopeValue { sights: vec![Sight { place: Place::whole_world(id("another world")), window: Window::ALWAYS, floor: level::RESTRICTED }], ..ann.clone() };
    let before_it = ScopeValue { sights: vec![Sight { place: whole(), window: Window { from: None, until: Some(Moment(10)) }, floor: level::RESTRICTED }], ..ann.clone() };
    for (value, why) in [(ScopeValue::nothing(id("ann"), Moment(1000)), "a value of no sight"), (elsewhere, "a sight of another world"), (before_it, "a window that ends before the row was written")] {
        assert!(read_row_by_one_reader(&view, &value, &sealed).is_none(), "{why} reads nothing, the writer's own row included");
    }
}
