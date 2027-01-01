use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_scope::audience::Shown;
use core_scope::level::{PRIVATE, PUBLIC, SEALED, UNSTAMPED};
use core_scope::route::{Carry, Route, Sorted};
use core_scope::words::{ROUTE_LEVEL, ROUTE_OUTSIDE};
use core_scope::{Axis, Moment, Place};

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.scope.ordered_route_sources"), &[label.as_bytes()])
}

#[test]
fn ordered_route_sources() {
    let world = Place::whole_world(id("world"));
    let foreign = Place::whole_world(id("foreign"));
    let project = |name| Place { project: Axis::One(id(name)), ..world };
    let wide = project("wide");
    let narrow = project("narrow");
    let mut multi = Route::new(Name::new("route.multi"), world, PUBLIC);
    multi.carries.push(Carry { bound: wide, floor: UNSTAMPED });
    assert_eq!(multi.check(&wide, UNSTAMPED), Ok(()));
    assert_eq!(multi.check(&narrow, PRIVATE).unwrap_err().word, ROUTE_LEVEL);
    assert_eq!(multi.check(&foreign, PUBLIC).unwrap_err().word, ROUTE_OUTSIDE);
    assert!(multi.sort_groups(&[]).is_empty());

    let row = |name, place, level| Shown { row: id(name), place, written: Moment(10), level };
    let allowed = row("allowed", wide, UNSTAMPED);
    let high = row("high", narrow, PRIVATE);
    let away = row("away", foreign, PUBLIC);
    let private = row("private", wide, PRIVATE);
    let public = row("public", world, PUBLIC);
    let mixed = [allowed, high, private, away, high, allowed];
    assert_eq!(multi.sort(&mixed), Sorted {
        travels: vec![allowed.row, private.row, allowed.row],
        withheld: vec![high.row, away.row, high.row],
    });

    let ok = [private, public, allowed, row("narrow", narrow, PUBLIC)];
    let dep = [private, row("sealed", wide, SEALED)];
    let outside = [row("sealed", foreign, SEALED), public];
    assert_eq!(
        multi.sort_groups(&[&ok, &dep, &ok, &[high, public], &[private, away], &outside, &dep]),
        [Ok(()), Err(ROUTE_LEVEL), Ok(()), Err(ROUTE_LEVEL), Err(ROUTE_OUTSIDE),
         Err(ROUTE_OUTSIDE), Err(ROUTE_LEVEL)]
    );

    // A source id can occur at different places and levels within the same group.
    let clipped = Shown { level: PRIVATE, ..public };
    let elsewhere = Shown { place: foreign, ..public };
    for (group, first) in [
        ([public, clipped, elsewhere], ROUTE_LEVEL),
        ([public, elsewhere, clipped], ROUTE_OUTSIDE),
    ] {
        assert_eq!(multi.check_all(&group).unwrap_err().word, first);
        assert_eq!(
            multi.sort_groups(&[&group, &[public, public], &[public, clipped], &group]),
            [Err(ROUTE_OUTSIDE), Ok(()), Err(ROUTE_LEVEL), Err(ROUTE_OUTSIDE)]
        );
    }

    let single = Route::new(Name::new("route.single"), world, PRIVATE);
    assert_eq!(single.check_all(&[public, private]), Ok(()));
    assert_eq!(
        single.sort_groups(&[&[public, private], &[public, allowed], &[allowed, away], &[public, allowed]]),
        [Ok(()), Err(ROUTE_LEVEL), Err(ROUTE_OUTSIDE), Err(ROUTE_LEVEL)]
    );
    let none = Route { name: Name::new("route.none"), carries: vec![] };
    assert!(none.sort_groups(&[]).is_empty());
    assert_eq!(none.sort_groups(&[&[public], &[public]]), [Err(ROUTE_OUTSIDE), Err(ROUTE_OUTSIDE)]);
}
