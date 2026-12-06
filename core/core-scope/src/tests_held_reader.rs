//! The judge of a held row (`held_row_readable`; the row only named holders read): a named person holder reads, no
//! other member does; the Owner reads every held row (PERSONBAND-OWNER-READ); a power holder reads nothing yet; and the place,
//! moment and sources still admit every reader (the judge narrows, it never widens).

use crate::audience::Shown;
use crate::reader::{Asked, Proved, Sources, held_row_readable, reader_scope};
use crate::test_values::id;
use crate::{Axis, Moment, Place, ScopeValue, Sight, Window, level};
use core_base::register::Name;
use core_rows::memory::{Holder, Holders};

#[test]
fn a_held_row_is_read_by_its_named_holders_and_by_the_owner() {
    let world = id("w1");
    let home = Place::whole_world(world);
    let room = Place { relationship: Axis::One(id("room")), ..home };
    let member = |who: &str, place: Place| reader_scope(id(who), Moment(9), Proved::Sights(&[Sight { place, window: Window::ALWAYS, floor: level::RESTRICTED }]));
    let readers = [
        reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world] }),
        member("writer", home),
        member("another member", home),
        member("writer", Place { relationship: Axis::One(id("elsewhere")), ..home }),
        ScopeValue::nothing(id("writer"), Moment(9)),
    ];
    let asked = Asked { row: Shown { row: id("row"), place: room, written: Moment(5), level: level::PRIVATE }, sources: Sources::Proved(Vec::new()), body: () };
    let who_reads = |holders: &Holders, asked: &Asked<()>| readers.clone().map(|r| held_row_readable(&r, holders, asked));
    let writers = Holders::of_writer(id("writer"));
    assert_eq!(who_reads(&writers, &asked), [true, true, false, false, false], "the writer and the Owner; not another member; not at a place the writer does not reach; not to a scope of no sight");
    let sealed = Asked { row: Shown { level: level::SEALED, ..asked.row }, ..asked.clone() };
    assert_eq!(who_reads(&writers, &sealed), [true, true, false, false, false], "the band is Memory's other test: this judge compares the holder");
    let unproved = Asked { sources: Sources::Unproved, ..asked.clone() };
    assert_eq!(who_reads(&writers, &unproved), [false; 5], "unproved sources reach nobody, holder or Owner");
    let by_power = Holders { named: vec![Holder::Power(Name::new("app.admin"))] };
    assert_eq!(who_reads(&by_power, &asked), [true, false, false, false, false], "a power holder reads nothing until powers are judged; the Owner reads");
    let nobody = Holders { named: Vec::new() };
    assert_eq!(who_reads(&nobody, &asked), [true, false, false, false, false], "a row whose last holder went is read by the Owner alone");
}
