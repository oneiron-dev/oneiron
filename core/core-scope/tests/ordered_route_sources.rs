use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_scope::audience::Shown;
use core_scope::route::{Carry, Route, Sorted};
use core_scope::{Axis, Moment, Place, level, words};

const TEST_PURPOSE: Purpose = Purpose::new("test.scope.ordered_route_sources");

fn id(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn shown(label: &str, place: Place, written: u64, band: u8) -> Shown {
    Shown {
        row: id(label),
        place,
        written: Moment(written),
        level: band,
    }
}

#[test]
fn ordered_route_sources() {
    let open_world = Place::whole_world(id("world-open"));
    let closed_world = Place::whole_world(id("world-closed"));
    let wide_project = Place {
        project: Axis::One(id("project-wide")),
        ..open_world
    };
    let narrow_project = Place {
        project: Axis::One(id("project-narrow")),
        ..open_world
    };

    // Overlapping carries: any containing carry with inclusive upper band bound lets a row travel.
    let multi = Route {
        name: Name::new("route.multi"),
        carries: vec![
            Carry {
                bound: open_world,
                floor: level::PUBLIC,
            },
            Carry {
                bound: wide_project,
                floor: level::UNSTAMPED,
            },
        ],
    };

    let ok_world_public = shown("ok-world-public", open_world, 1, level::PUBLIC);
    let ok_wide_private = shown("ok-wide-private", wide_project, 2, level::PRIVATE);
    let ok_wide_unstamped = shown("ok-wide-unstamped", wide_project, 3, level::UNSTAMPED);
    let ok_narrow_public = shown("ok-narrow-public", narrow_project, 4, level::PUBLIC);
    let bad_narrow_private = shown("bad-narrow-private", narrow_project, 5, level::PRIVATE);
    let bad_wide_sealed = shown("bad-wide-sealed", wide_project, 6, level::SEALED);
    let bad_outside_public = shown("bad-outside-public", closed_world, 7, level::PUBLIC);
    let bad_outside_sealed = shown("bad-outside-sealed", closed_world, 8, level::SEALED);

    // Empty outer list yields empty verdicts.
    assert!(multi.sort_groups(&[]).is_empty());

    // Top-floor semantics, sort multiplicity/order, and check_all first-refusal semantics stay intact.
    assert_eq!(multi.check(&wide_project, level::UNSTAMPED), Ok(()));
    assert_eq!(
        multi
            .check(&narrow_project, level::PRIVATE)
            .unwrap_err()
            .word,
        words::ROUTE_LEVEL
    );
    assert_eq!(
        multi.check(&closed_world, level::PUBLIC).unwrap_err().word,
        words::ROUTE_OUTSIDE
    );

    let mixed = [
        ok_wide_unstamped,
        bad_narrow_private,
        ok_wide_unstamped,
        bad_outside_public,
        bad_narrow_private,
    ];
    assert_eq!(
        multi.sort(&mixed),
        Sorted {
            travels: vec![ok_wide_unstamped.row, ok_wide_unstamped.row],
            withheld: vec![
                bad_narrow_private.row,
                bad_outside_public.row,
                bad_narrow_private.row,
            ],
        }
    );

    let level_then_outside = [bad_narrow_private, bad_outside_public];
    let outside_then_level = [bad_outside_public, bad_narrow_private];
    assert_eq!(
        multi.check_all(&level_then_outside).unwrap_err().word,
        words::ROUTE_LEVEL
    );
    assert_eq!(
        multi.check_all(&outside_then_level).unwrap_err().word,
        words::ROUTE_OUTSIDE
    );

    // Root-with-dependencies groups: Ok(()) iff all travel, else ROUTE_OUTSIDE before ROUTE_LEVEL
    // regardless of source order, preserving outer order and duplicates.
    let g_all_travel = [
        ok_wide_private,
        ok_world_public,
        ok_wide_unstamped,
        ok_narrow_public,
    ];
    let g_dep_level = [ok_wide_private, bad_wide_sealed];
    let g_root_level = [bad_narrow_private, ok_world_public];
    let g_dep_outside = [ok_wide_private, bad_outside_public];
    let g_root_outside = [bad_outside_sealed, ok_world_public];
    let g_mixed_level_first = [
        ok_world_public,
        bad_narrow_private,
        ok_wide_unstamped,
        bad_outside_public,
    ];
    let g_mixed_outside_first = [
        ok_world_public,
        bad_outside_public,
        ok_wide_unstamped,
        bad_wide_sealed,
    ];
    let g_dup_ok = [ok_world_public, ok_world_public];

    // Duplicate row ID inside one group with distinct placement/band.
    let shared_ok = shown("shared-row", open_world, 10, level::PUBLIC);
    let shared_level = shown("shared-row", open_world, 10, level::PRIVATE);
    let shared_outside = shown("shared-row", closed_world, 10, level::PUBLIC);
    let g_shared_level = [shared_ok, shared_level];
    let g_shared_outside = [shared_ok, shared_level, shared_outside];

    let groups: [&[Shown]; 12] = [
        &g_all_travel,
        &g_dep_level,
        &g_all_travel,
        &g_mixed_level_first,
        &g_mixed_outside_first,
        &g_root_level,
        &g_dep_outside,
        &g_root_outside,
        &g_dup_ok,
        &g_shared_level,
        &g_shared_outside,
        &g_dep_level,
    ];

    assert_eq!(
        multi.sort_groups(&groups),
        vec![
            Ok(()),
            Err(words::ROUTE_LEVEL),
            Ok(()),
            Err(words::ROUTE_OUTSIDE),
            Err(words::ROUTE_OUTSIDE),
            Err(words::ROUTE_LEVEL),
            Err(words::ROUTE_OUTSIDE),
            Err(words::ROUTE_OUTSIDE),
            Ok(()),
            Err(words::ROUTE_LEVEL),
            Err(words::ROUTE_OUTSIDE),
            Err(words::ROUTE_LEVEL),
        ]
    );

    // Single-carry route constructed with Route::new.
    let single = Route::new(Name::new("route.single"), open_world, level::PRIVATE);
    let s_ok = [ok_world_public, ok_wide_private];
    let s_unstamped = [ok_world_public, ok_wide_unstamped];
    let s_level_and_outside = [ok_wide_unstamped, bad_outside_public];
    assert_eq!(single.check_all(&s_ok), Ok(()));
    assert_eq!(
        single.sort_groups(&[&s_ok, &s_unstamped, &s_level_and_outside, &s_unstamped]),
        vec![
            Ok(()),
            Err(words::ROUTE_LEVEL),
            Err(words::ROUTE_OUTSIDE),
            Err(words::ROUTE_LEVEL),
        ]
    );

    // Empty route lets nothing travel and fails with ROUTE_OUTSIDE; empty outer list stays empty.
    let none = Route {
        name: Name::new("route.none"),
        carries: vec![],
    };
    assert!(none.sort_groups(&[]).is_empty());
    let single_public = [ok_world_public];
    assert_eq!(
        none.sort_groups(&[&single_public, &single_public]),
        vec![Err(words::ROUTE_OUTSIDE), Err(words::ROUTE_OUTSIDE)]
    );
}
