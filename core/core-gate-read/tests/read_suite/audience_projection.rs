//! Security and regression tests for `Audience::bind_model`.
//!
//! When the Gate projects served sources onto a model route, `Route::check_all` judges the
//! carried subset while Scope's audience rule must still judge every served source (not just
//! carried survivors) and return the full `AudienceBound` with sorted, distinct row ids.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::judge::{Audience, words as judge_words};
use core_gate_read::view::Reader;
use core_rows::scope::{Axis, Moment, Place, Window, level};
use core_scope::addressed::Addressed;
use core_scope::audience::Shown;
use core_scope::reader::{Source, Sources};
use core_scope::route::{Carry, Route};
use core_scope::{Member, Roster, ScopeValue, Sight};

const TEST_PURPOSE: Purpose = Purpose::new("test.gate.audience_projection");

fn id(label: &str) -> Id {
    Id::of(TEST_PURPOSE, &[label.as_bytes()])
}

fn world(label: &str) -> Place {
    Place::whole_world(id(label))
}

fn sub_place(world_label: &str, project_label: &str) -> Place {
    Place {
        project: Axis::One(id(project_label)),
        ..world(world_label)
    }
}

fn shown(label: &str, place: Place, written: u64, band: u8) -> Shown {
    Shown {
        row: id(label),
        place,
        written: Moment(written),
        level: band,
    }
}

fn source(label: &str, place: Place, written: u64, band: u8) -> Source {
    Source {
        shown: shown(label, place, written, band),
        to: None,
    }
}

fn member(who: Id, window: Window) -> Member {
    Member {
        who,
        window,
        role: None,
    }
}

fn reader_with_sights(who: Id, at: Moment, sights: Vec<Sight>) -> Reader {
    Reader::Value(ScopeValue {
        reader: who,
        at,
        sights,
    })
}

fn full_sight(place: Place, floor: u8) -> Sight {
    Sight {
        place,
        window: Window::ALWAYS,
        floor,
    }
}

fn cloud_route(bound: Place, floor: u8) -> Route {
    Route::new(Name::new("route.provider"), bound, floor)
}

fn sorted_ids(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids.dedup();
    ids
}

#[test]
fn audience_projection() {
    let at = Moment(100);
    let public_world = world("world_public");
    let private_world = world("world_private");

    let carried_a = source("doc_public_a", public_world, 10, level::PUBLIC);
    let carried_b = source("doc_public_b", public_world, 20, level::PUBLIC);
    let withheld_private = source("doc_private", private_world, 30, level::PRIVATE);
    let withheld_restricted = source("doc_restricted", public_world, 40, level::RESTRICTED);

    // Unsorted and containing a duplicate entry; `AudienceBound.rows` must still be sorted
    // and distinct and contain every served row id, not just carried survivors.
    let served = Sources::Proved(vec![
        withheld_restricted.clone(),
        carried_b.clone(),
        withheld_private.clone(),
        carried_a.clone(),
        withheld_private.clone(),
    ]);
    let carried = Sources::Proved(vec![carried_b.clone(), carried_a.clone()]);

    let owner_id = id("owner");
    let reader_full_id = id("reader_full");
    let reader_public_id = id("reader_public");
    let destination_id = id("room_main");

    let route = cloud_route(public_world, level::PUBLIC);

    // Audience where every reader may see all served sources, including withheld ones.
    let eligible_audience = Audience {
        destination: Roster {
            of: destination_id,
            members: vec![
                member(owner_id, Window::ALWAYS),
                member(reader_full_id, Window::ALWAYS),
            ],
        },
        contacts: Vec::new(),
        readers: vec![
            Reader::Everything {
                reader: owner_id,
                at,
            },
            reader_with_sights(
                reader_full_id,
                at,
                vec![
                    full_sight(public_world, level::RESTRICTED),
                    full_sight(private_world, level::RESTRICTED),
                ],
            ),
        ],
        route: Some(route.clone()),
        proved_members: [owner_id, reader_full_id].into_iter().collect(),
    };

    // Existing `bind_sources` rejects `served` on the route because withheld rows may not travel.
    let err = eligible_audience
        .bind_sources(&served, at)
        .expect_err("bind_sources checks route against all served rows");
    assert_eq!(err.word, core_scope::words::ROUTE_LEVEL);

    // `bind_model` checks the route only on `carried` and binds all `served` rows to the audience.
    let bound = eligible_audience
        .bind_model(&served, &carried, at)
        .expect("eligible audience binds full served set when carried subset passes route");
    assert_eq!(bound.destination, destination_id);
    assert_eq!(bound.at, at);
    assert_eq!(bound.readers, sorted_ids(vec![owner_id, reader_full_id]));
    assert_eq!(
        bound.rows,
        sorted_ids(vec![
            carried_a.shown.row,
            carried_b.shown.row,
            withheld_private.shown.row,
            withheld_restricted.shown.row,
        ])
    );

    // Adding a reader who may see the carried rows but not the withheld private/restricted rows:
    // `bind_sources(&carried)` would succeed, proving survivors alone are insufficient.
    let wider_audience = Audience {
        destination: Roster {
            of: destination_id,
            members: vec![
                member(owner_id, Window::ALWAYS),
                member(reader_full_id, Window::ALWAYS),
                member(reader_public_id, Window::ALWAYS),
            ],
        },
        contacts: Vec::new(),
        readers: vec![
            Reader::Everything {
                reader: owner_id,
                at,
            },
            reader_with_sights(
                reader_full_id,
                at,
                vec![
                    full_sight(public_world, level::RESTRICTED),
                    full_sight(private_world, level::RESTRICTED),
                ],
            ),
            reader_with_sights(
                reader_public_id,
                at,
                vec![full_sight(public_world, level::PUBLIC)],
            ),
        ],
        route: Some(route),
        proved_members: [owner_id, reader_full_id, reader_public_id]
            .into_iter()
            .collect(),
    };

    assert!(
        wider_audience.bind_sources(&carried, at).is_ok(),
        "carried survivors alone would pass for the wider audience"
    );
    let refused = wider_audience
        .bind_model(&served, &carried, at)
        .expect_err("bind_model must still check non-carried served rows against every reader");
    assert_eq!(refused.word, core_scope::words::AUDIENCE_WIDER);
    assert!(refused.why.contains(&reader_public_id.to_string()));
    assert!(
        refused
            .why
            .contains(&withheld_private.shown.row.to_string())
    );
    assert!(
        refused
            .why
            .contains(&withheld_restricted.shown.row.to_string())
    );
}

#[test]
fn bind_model_requires_exact_source_subset_not_just_id() {
    let at = Moment(100);
    let w = world("world_public");
    let other_world = world("world_other");
    let project_place = sub_place("world_public", "proj_one");
    let owner_id = id("owner");

    let addressed = Addressed {
        recipients: vec![id("recipient_a")],
        roles: vec![Name::new("test.role.member")],
        excluded: vec![id("excluded_a")],
    };
    let served_row = Source {
        shown: shown("doc_target", w, 25, level::PRIVATE),
        to: Some(addressed.clone()),
    };
    let served_unaddressed = source("doc_plain", w, 30, level::PUBLIC);
    let served = Sources::Proved(vec![served_row.clone(), served_unaddressed.clone()]);

    let audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        route: Some(Route {
            name: Name::new("route.wide"),
            carries: vec![
                Carry {
                    bound: w,
                    floor: level::RESTRICTED,
                },
                Carry {
                    bound: other_world,
                    floor: level::RESTRICTED,
                },
            ],
        }),
        proved_members: [owner_id].into_iter().collect(),
    };

    // Exact match including address succeeds.
    let ok = audience
        .bind_model(&served, &Sources::Proved(vec![served_row.clone()]), at)
        .expect("exact matching addressed source is admitted");
    assert_eq!(
        ok.rows,
        sorted_ids(vec![served_row.shown.row, served_unaddressed.shown.row])
    );

    // Every single field forgery must be refused even when row id matches.
    let forged_cases = [
        // Unknown id not present in served.
        source("doc_unknown", w, 25, level::PUBLIC),
        // Different world in place.
        Source {
            shown: Shown {
                place: other_world,
                ..served_row.shown
            },
            to: Some(addressed.clone()),
        },
        // Different sub-place within same world.
        Source {
            shown: Shown {
                place: project_place,
                ..served_row.shown
            },
            to: Some(addressed.clone()),
        },
        // Different written moment.
        Source {
            shown: Shown {
                written: Moment(26),
                ..served_row.shown
            },
            to: Some(addressed.clone()),
        },
        // Downgraded band (e.g., forged PUBLIC to bypass a route floor).
        Source {
            shown: Shown {
                level: level::PUBLIC,
                ..served_row.shown
            },
            to: Some(addressed.clone()),
        },
        // Stripped address (`Some` -> `None`).
        Source {
            shown: served_row.shown,
            to: None,
        },
        // Added address (`None` -> `Some`).
        Source {
            shown: served_unaddressed.shown,
            to: Some(addressed.clone()),
        },
        // Altered recipients in address.
        Source {
            shown: served_row.shown,
            to: Some(Addressed {
                recipients: vec![id("recipient_b")],
                ..addressed.clone()
            }),
        },
        // Altered roles in address.
        Source {
            shown: served_row.shown,
            to: Some(Addressed {
                roles: vec![Name::new("test.role.other")],
                ..addressed.clone()
            }),
        },
        // Altered excluded list in address.
        Source {
            shown: served_row.shown,
            to: Some(Addressed {
                excluded: Vec::new(),
                ..addressed.clone()
            }),
        },
    ];

    for forged in forged_cases {
        let err = audience
            .bind_model(&served, &Sources::Proved(vec![forged]), at)
            .expect_err("mutated or extra carried source must be refused");
        assert_eq!(err.word, judge_words::SOURCE_UNPROVED);
    }

    // Carrying a valid source PLUS one forged source must also be refused.
    let err = audience
        .bind_model(
            &served,
            &Sources::Proved(vec![
                served_unaddressed.clone(),
                source("doc_extra", w, 10, level::PUBLIC),
            ]),
            at,
        )
        .expect_err("subset check must reject when any carried entry is missing from served");
    assert_eq!(err.word, judge_words::SOURCE_UNPROVED);

    // Same row id appearing at two distinct served versions (older PUBLIC, newer RESTRICTED):
    // carrying the exact PUBLIC entry succeeds only if every reader admits BOTH versions.
    let v1_public = source("doc_versioned", w, 10, level::PUBLIC);
    let v2_restricted = source("doc_versioned", w, 20, level::RESTRICTED);
    let versioned_served = Sources::Proved(vec![v1_public.clone(), v2_restricted]);
    let versioned_carried = Sources::Proved(vec![v1_public.clone()]);

    let bound = audience
        .bind_model(&versioned_served, &versioned_carried, at)
        .expect("owner sees both versions of the same row id");
    assert_eq!(bound.rows, vec![v1_public.shown.row]);

    let limited_id = id("reader_public_only");
    let limited_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(limited_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![reader_with_sights(
            limited_id,
            at,
            vec![full_sight(w, level::PUBLIC)],
        )],
        route: Some(cloud_route(w, level::PUBLIC)),
        proved_members: [limited_id].into_iter().collect(),
    };
    let err = limited_audience
        .bind_model(&versioned_served, &versioned_carried, at)
        .expect_err("non-carried restricted version of same row id must still fail audience check");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
}
