//! Who reads a row of a plain table, rule by rule (need G95): each rule of the closed list shows
//! and hides the right reader, the Owner included; a kind with no rule reads as before; a sealed
//! row opens for the Owner alone under every rule, and unproved sources reach nobody.

use crate::audience::Shown;
use crate::reader::{PlainRow, Proved, Sources, plain_row_readable, reader_scope};
use crate::test_values::id;
use crate::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_rows::store::ReaderRule;

#[test]
fn each_reader_rule_of_a_plain_table_shows_and_hides_the_right_reader_and_a_sealed_row_opens_for_the_owner_alone() {
    let world = id("w1");
    let whole = Place::whole_world(world);
    let room = Place { relationship: Axis::One(id("room")), ..whole };
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..whole };
    let scope = |who: &str, places: &[Place]| {
        let sights: Vec<Sight> = places.iter().map(|p| Sight { place: *p, window: Window::ALWAYS, floor: level::RESTRICTED }).collect();
        reader_scope(id(who), Moment(9), Proved::Sights(&sights))
    };
    // The readers, in the order of every row of answers below.
    let readers = [
        reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world] }),
        scope("a member in the room", &[room]),
        scope("subject", &[elsewhere]),
        scope("a member elsewhere", &[elsewhere]),
        scope("a member of both", &[room, elsewhere]),
        ScopeValue::nothing(id("subject"), Moment(9)),
    ];
    let at = |place, level| Shown { row: id("row"), place, written: Moment(5), level };
    let source = at(elsewhere, level::PRIVATE);
    // A row in the room that names "subject" and one source that sits elsewhere.
    let row = |level: u8, sources: Sources| PlainRow { row: at(room, level), subject: Some(id("subject")), sources };
    let who_reads = |rule, asked: &PlainRow| readers.clone().map(|r| plain_row_readable(rule, &r, asked));
    let plain = row(level::UNSTAMPED, Sources::unaddressed(vec![source]));

    assert_eq!(who_reads(ReaderRule::Undeclared, &plain), [true; 6], "no rule declared: Scope narrows nothing, as before the rule");
    assert_eq!(who_reads(ReaderRule::AnyoneInThePlace, &plain), [true, true, false, false, true, false], "anyone in the place");
    assert_eq!(who_reads(ReaderRule::SubjectAndOwner, &plain), [true, false, true, false, false, false], "the subject and the Owner; a scope of no sight is shown nothing");
    assert_eq!(who_reads(ReaderRule::ReadersOfSources, &plain), [true, false, false, false, true, false], "whoever may read the row's place and its source");
    let names_none = row(level::UNSTAMPED, Sources::unaddressed(vec![]));
    assert_eq!(who_reads(ReaderRule::ReadersOfSources, &names_none), [true, false, false, false, false, false], "a row that names no source proves nobody's reading but the Owner's");
    let no_subject = PlainRow { subject: None, ..plain.clone() };
    assert_eq!(who_reads(ReaderRule::SubjectAndOwner, &no_subject), [true, false, false, false, false, false], "a row that names no subject is the Owner's");

    let sealed = row(level::SEALED, Sources::unaddressed(vec![source]));
    let unproved = row(level::UNSTAMPED, Sources::Unproved);
    for rule in [ReaderRule::Undeclared, ReaderRule::AnyoneInThePlace, ReaderRule::SubjectAndOwner, ReaderRule::ReadersOfSources] {
        assert_eq!(who_reads(rule, &sealed), [true, false, false, false, false, false], "{rule:?}: a sealed row is sealed from everyone else, and the Owner opens it");
        assert_eq!(who_reads(rule, &unproved), [false; 6], "{rule:?}: unproved sources reach nobody, the Owner included");
    }
}

/// "A sealed row is sealed from everyone else": its own writer opens it where that writer reaches its place, its
/// moment and every source; no other reader does, and no row below the sealed band is opened by this rule.
#[test]
fn a_sealed_row_is_opened_by_its_writer_alone_and_only_where_the_writer_reaches_it() {
    use crate::reader::{Asked, sealed_row_opened_by_its_writer};
    let at = |band: u8| crate::audience::Shown { row: id("row"), place: Place::whole_world(id("w")), written: Moment(5), level: band };
    let value = |name: &str, world: &str, floor: u8| ScopeValue { reader: id(name), at: Moment(9), sights: vec![Sight { place: Place::whole_world(id(world)), window: Window::ALWAYS, floor }] };
    let sealed = Asked { row: at(level::SEALED), sources: Sources::unaddressed(vec![at(level::SENSITIVE)]), body: () };
    let ann = value("ann", "w", level::SENSITIVE);
    assert!(sealed_row_opened_by_its_writer(&ann, id("ann"), &sealed), "the writer, who reaches the place and the source");
    assert!(!sealed_row_opened_by_its_writer(&value("bo", "w", level::RESTRICTED), id("ann"), &sealed), "another reader of the same place");
    assert!(!sealed_row_opened_by_its_writer(&value("ann", "other", level::RESTRICTED), id("ann"), &sealed), "the writer, from another world");
    assert!(!sealed_row_opened_by_its_writer(&value("ann", "w", level::PRIVATE), id("ann"), &sealed), "the writer, below the band of a source");
    assert!(!sealed_row_opened_by_its_writer(&ann, id("ann"), &Asked { sources: Sources::Unproved, ..sealed.clone() }), "unproved sources open to no one");
    assert!(!sealed_row_opened_by_its_writer(&ann, id("ann"), &Asked { row: at(level::RESTRICTED), ..sealed.clone() }), "a row below the sealed band is not this rule's");
}
