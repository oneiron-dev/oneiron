//! Security and regression tests for `Audience::bind_model`.
//!
//! When the Gate projects served sources onto a model route, `Route::check_all` judges the
//! carried subset while Scope's audience rule must still judge every served source (not just
//! carried survivors) and return the full `AudienceBound` with sorted, distinct row ids.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_gate_read::judge::{Audience, words as judge_words};
use core_gate_read::view::Reader;
use core_gate_read::words as gate_words;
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
fn bind_model_requires_both_sets_proved() {
    let at = Moment(100);
    let w = world("world_public");
    let row = source("doc_one", w, 10, level::PUBLIC);
    let proved = Sources::Proved(vec![row]);
    let owner_id = id("owner");

    let with_route = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        route: Some(cloud_route(w, level::SEALED)),
    };

    for (served, carried) in [
        (&Sources::Unproved, &proved),
        (&proved, &Sources::Unproved),
        (&Sources::Unproved, &Sources::Unproved),
        (&Sources::Unproved, &Sources::Proved(Vec::new())),
    ] {
        let err = with_route
            .bind_model(served, carried, at)
            .expect_err("unproved sources must be refused even for the owner");
        assert_eq!(err.word, judge_words::SOURCE_UNPROVED);
    }

    // Unproved check runs before route presence check (SC26).
    let without_route = Audience {
        route: None,
        ..with_route
    };
    let err = without_route
        .bind_model(&Sources::Unproved, &proved, at)
        .expect_err("unproved served must be refused");
    assert_eq!(err.word, judge_words::SOURCE_UNPROVED);
    let err = without_route
        .bind_model(&proved, &Sources::Unproved, at)
        .expect_err("unproved carried must be refused");
    assert_eq!(err.word, judge_words::SOURCE_UNPROVED);
}

#[test]
fn bind_model_requires_bound_route_and_nonempty_carried() {
    let at = Moment(100);
    let w = world("world_public");
    let row = source("doc_one", w, 10, level::PUBLIC);
    let proved = Sources::Proved(vec![row]);
    let empty = Sources::Proved(Vec::new());
    let owner_id = id("owner");

    let base_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        route: None,
    };

    let err = base_audience
        .bind_model(&proved, &proved, at)
        .expect_err("missing bound route must be refused");
    assert_eq!(err.word, gate_words::ROUTE_REFUSED);

    let with_route = Audience {
        route: Some(cloud_route(w, level::PUBLIC)),
        ..base_audience.clone()
    };

    let err = with_route
        .bind_model(&proved, &empty, at)
        .expect_err("empty carried subset of nonempty served must be refused");
    assert_eq!(err.word, gate_words::ROUTE_REFUSED);

    let err = with_route
        .bind_model(&empty, &empty, at)
        .expect_err("empty carried with empty served must be refused");
    assert_eq!(err.word, gate_words::ROUTE_REFUSED);

    let closed_route = Audience {
        route: Some(Route {
            name: Name::new("route.closed"),
            carries: Vec::new(),
        }),
        ..base_audience
    };
    let err = closed_route
        .bind_model(&proved, &proved, at)
        .expect_err("route carrying nothing refuses carried sources");
    assert_eq!(err.word, core_scope::words::ROUTE_OUTSIDE);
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
    };
    let err = limited_audience
        .bind_model(&versioned_served, &versioned_carried, at)
        .expect_err("non-carried restricted version of same row id must still fail audience check");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
}

#[test]
fn bind_model_route_checks_all_carried_sources() {
    let at = Moment(100);
    let public_world = world("world_public");
    let private_world = world("world_private");
    let owner_id = id("owner");

    let ok_row = source("doc_ok", public_world, 10, level::PUBLIC);
    let outside_row = source("doc_outside", private_world, 15, level::PUBLIC);
    let high_band_row = source("doc_high", public_world, 20, level::RESTRICTED);

    let served = Sources::Proved(vec![
        ok_row.clone(),
        outside_row.clone(),
        high_band_row.clone(),
    ]);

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
        route: Some(cloud_route(public_world, level::PRIVATE)),
    };

    // Outside place on second carried entry -> ROUTE_OUTSIDE.
    let err = audience
        .bind_model(
            &served,
            &Sources::Proved(vec![ok_row.clone(), outside_row]),
            at,
        )
        .expect_err("route must reject carried row outside route place");
    assert_eq!(err.word, core_scope::words::ROUTE_OUTSIDE);

    // Band above route floor on second carried entry -> ROUTE_LEVEL.
    let err = audience
        .bind_model(
            &served,
            &Sources::Proved(vec![ok_row.clone(), high_band_row]),
            at,
        )
        .expect_err("route must reject carried row above route floor");
    assert_eq!(err.word, core_scope::words::ROUTE_LEVEL);

    // Duplicate exact carried source still passes route and deduplicates bound rows.
    let bound = audience
        .bind_model(&served, &Sources::Proved(vec![ok_row.clone(), ok_row]), at)
        .expect("admitted carried subset binds all served rows");
    assert_eq!(
        bound.rows,
        sorted_ids(vec![id("doc_ok"), id("doc_outside"), id("doc_high")])
    );
}

#[test]
fn bind_model_applies_full_audience_check_to_all_served_sources() {
    let at = Moment(100);
    let public_world = world("world_public");
    let private_world = world("world_private");

    let carried_row = source("doc_carried", public_world, 60, level::PUBLIC);
    let older_row = source("doc_older", public_world, 10, level::PUBLIC);
    let higher_band_row = source("doc_higher_band", public_world, 60, level::RESTRICTED);
    let private_world_row = source("doc_other_world", private_world, 60, level::RESTRICTED);
    let sealed_other_world = source("doc_sealed_other", private_world, 60, level::SEALED);

    let route = cloud_route(public_world, level::PUBLIC);

    // 1. Non-carried served row fails Unseeable::Window for a newcomer.
    let late_id = id("reader_late");
    let late_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(late_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![reader_with_sights(
            late_id,
            at,
            vec![Sight {
                place: public_world,
                window: Window {
                    from: Some(Moment(50)),
                    until: None,
                },
                floor: level::RESTRICTED,
            }],
        )],
        route: Some(route.clone()),
    };
    let err = late_audience
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), older_row]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect_err("newcomer must not be shown older non-carried served row");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
    assert!(
        err.why
            .contains(core_scope::words::AUDIENCE_WINDOW.as_str())
    );

    // 2. Non-carried served row fails Unseeable::Level.
    let low_id = id("reader_low");
    let low_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(low_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![reader_with_sights(
            low_id,
            at,
            vec![full_sight(public_world, level::PRIVATE)],
        )],
        route: Some(route.clone()),
    };
    let err = low_audience
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), higher_band_row.clone()]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect_err("reader below band must be refused non-carried served row");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
    assert!(err.why.contains(core_scope::words::AUDIENCE_LEVEL.as_str()));

    // 3. Contact named in `contacts` is checked against non-carried served rows too,
    //    and a contact with no Reader value fails with Unseeable::NoValue.
    let owner_id = id("owner");
    let contact_id = id("contact_guest");
    let contact_limited = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: vec![contact_id],
        readers: vec![
            Reader::Everything {
                reader: owner_id,
                at,
            },
            reader_with_sights(
                contact_id,
                at,
                vec![full_sight(public_world, level::PUBLIC)],
            ),
        ],
        route: Some(route.clone()),
    };
    let err = contact_limited
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), higher_band_row.clone()]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect_err("contact must be checked against non-carried served rows");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
    assert!(err.why.contains(&contact_id.to_string()));

    let missing_value_contact = Audience {
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        ..contact_limited
    };
    let err = missing_value_contact
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), higher_band_row]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect_err("contact without scope value sees nothing");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
    assert!(
        err.why
            .contains(core_scope::words::AUDIENCE_NO_VALUE.as_str())
    );

    // 4. `Reader::EveryWorld` builds sights over ALL worlds in `served` (not just `carried`),
    //    so it admits a non-carried RESTRICTED row in another world, yet refuses a SEALED row,
    //    while `Reader::Everything` (Owner) admits even a non-carried SEALED row in another world.
    let every_world_id = id("reader_every_world");
    let former_id = id("reader_former");
    let every_world_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![
                member(every_world_id, Window::ALWAYS),
                // Membership ended before `at`: not a reader at `at`.
                member(
                    former_id,
                    Window {
                        from: Some(Moment(1)),
                        until: Some(Moment(50)),
                    },
                ),
            ],
        },
        contacts: Vec::new(),
        readers: vec![Reader::EveryWorld {
            reader: every_world_id,
            at,
        }],
        route: Some(route.clone()),
    };
    let bound = every_world_audience
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), private_world_row.clone()]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect("EveryWorld reader sees non-carried RESTRICTED row in another world");
    assert_eq!(bound.readers, vec![every_world_id]);
    assert_eq!(
        bound.rows,
        sorted_ids(vec![carried_row.shown.row, private_world_row.shown.row])
    );

    let err = every_world_audience
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), sealed_other_world.clone()]),
            &Sources::Proved(vec![carried_row.clone()]),
            at,
        )
        .expect_err("EveryWorld reader cannot see non-carried SEALED row");
    assert_eq!(err.word, core_scope::words::AUDIENCE_WIDER);
    assert!(err.why.contains(core_scope::words::AUDIENCE_LEVEL.as_str()));

    let owner_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        route: Some(route),
    };
    let bound = owner_audience
        .bind_model(
            &Sources::Proved(vec![carried_row.clone(), sealed_other_world.clone()]),
            &Sources::Proved(vec![carried_row]),
            at,
        )
        .expect("Owner sees non-carried SEALED row in another world");
    assert_eq!(
        bound.rows,
        sorted_ids(vec![id("doc_carried"), sealed_other_world.shown.row])
    );
}

#[test]
fn bind_sources_remains_unchanged() {
    let at = Moment(100);
    let w = world("world_public");
    let owner_id = id("owner");
    let public_row = source("doc_public", w, 10, level::PUBLIC);
    let restricted_row = source("doc_restricted", w, 20, level::RESTRICTED);

    let no_route_audience = Audience {
        destination: Roster {
            of: id("room"),
            members: vec![member(owner_id, Window::ALWAYS)],
        },
        contacts: Vec::new(),
        readers: vec![Reader::Everything {
            reader: owner_id,
            at,
        }],
        route: None,
    };

    // Unproved still fails with SOURCE_UNPROVED.
    let err = no_route_audience
        .bind_sources(&Sources::Unproved, at)
        .expect_err("bind_sources refuses unproved");
    assert_eq!(err.word, judge_words::SOURCE_UNPROVED);

    // Empty proved and route = None still succeed for `bind_sources`.
    let empty_bound = no_route_audience
        .bind_sources(&Sources::Proved(Vec::new()), at)
        .expect("bind_sources allows empty sources without a route");
    assert!(empty_bound.rows.is_empty());

    let bound = no_route_audience
        .bind_sources(
            &Sources::Proved(vec![restricted_row.clone(), public_row.clone()]),
            at,
        )
        .expect("bind_sources allows proved sources without a route");
    assert_eq!(
        bound.rows,
        sorted_ids(vec![public_row.shown.row, restricted_row.shown.row])
    );

    // With a route, `bind_sources` checks all sources on the route.
    let routed_audience = Audience {
        route: Some(cloud_route(w, level::PUBLIC)),
        ..no_route_audience
    };
    let err = routed_audience
        .bind_sources(&Sources::Proved(vec![public_row, restricted_row]), at)
        .expect_err("bind_sources runs Route::check_all over every source");
    assert_eq!(err.word, core_scope::words::ROUTE_LEVEL);
}
