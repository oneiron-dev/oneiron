//! Projection limits what travels. It never limits which sources every reader must be allowed to see.
use super::{Place, id, world};
use core_base::register::Name;
use core_gate_read::judge::{Audience, words as judge_words};
use core_gate_read::view::Reader;
use core_rows::scope::{Axis, Moment, Window, level::*};
use core_scope::addressed::Addressed;
use core_scope::audience::Shown;
use core_scope::reader::{Source, Sources};
use core_scope::route::{Carry, Route};
use core_scope::{Member, Roster, ScopeValue, Sight, words};

const AT: Moment = Moment(100);

fn shown(label: &str, place: Place, at: u64, level: u8) -> Shown {
    Shown {
        row: id(label),
        place,
        written: Moment(at),
        level,
    }
}

fn reader(name: &str, floor: u8, places: &[Place]) -> Reader {
    Reader::Value(ScopeValue {
        reader: id(name),
        at: AT,
        sights: places
            .iter()
            .map(|&place| Sight {
                place,
                window: Window::ALWAYS,
                floor,
            })
            .collect(),
    })
}

fn owner() -> Reader {
    Reader::Everything {
        reader: id("owner"),
        at: AT,
    }
}

fn audience(readers: Vec<Reader>, places: &[Place], floor: u8) -> Audience {
    let ids = readers.iter().map(Reader::id);
    Audience {
        destination: Roster {
            of: id("room"),
            members: ids
                .clone()
                .map(|who| Member {
                    who,
                    window: Window::ALWAYS,
                    role: None,
                })
                .collect(),
        },
        contacts: vec![],
        proved_members: ids.collect(),
        readers,
        route: Some(Route {
            name: Name::new("route.provider"),
            carries: places.iter().map(|&bound| Carry { bound, floor }).collect(),
        }),
    }
}

#[test]
fn audience_projection() {
    let (w, other) = (world("public"), world("private-world"));
    let a = shown("a", w, 10, PUBLIC);
    let b = shown("b", w, 20, PUBLIC);
    let private = shown("private", other, 30, PRIVATE);
    let restricted = shown("restricted", w, 40, RESTRICTED);
    let served = Sources::unaddressed([restricted, b, private, a, private]);
    let full = reader("full", RESTRICTED, &[w, other]);
    let public = reader("public-only", PUBLIC, &[w]);
    let eligible = audience(vec![owner(), full.clone()], &[w], PUBLIC);
    let wider = audience(vec![owner(), full, public], &[w], PUBLIC);
    assert_eq!(
        eligible.bind_sources(&served, AT).unwrap_err().word,
        words::ROUTE_LEVEL
    );

    let mut readers = [id("owner"), id("full")];
    let mut rows = [a.row, b.row, private.row, restricted.row];
    readers.sort();
    rows.sort();
    for subset in [vec![a], vec![b], vec![b, a], vec![a, a, b]] {
        let carried = Sources::unaddressed(subset);
        let bound = eligible.bind_model(&served, &carried, AT).unwrap();
        assert_eq!((bound.destination, bound.at), (id("room"), AT));
        assert_eq!(bound.readers, readers);
        assert_eq!(bound.rows, rows);
        wider.bind_sources(&carried, AT).unwrap();
        let err = wider.bind_model(&served, &carried, AT).unwrap_err();
        assert_eq!(err.word, words::AUDIENCE_WIDER);
        for who in [id("public-only"), private.row, restricted.row] {
            assert!(err.why.contains(&who.to_string()), "{}", err.why);
        }
    }
}

#[test]
fn bind_model_requires_exact_source_subset_not_just_id() {
    let w = world("public");
    let addressed = Source {
        shown: shown("target", w, 25, PRIVATE),
        to: Some(Addressed {
            recipients: vec![id("recipient")],
            roles: vec![Name::new("test.role.member")],
            excluded: vec![id("excluded")],
        }),
    };
    let plain = Source {
        shown: shown("plain", w, 30, PUBLIC),
        to: None,
    };
    let served = Sources::Proved(vec![addressed.clone(), plain.clone()]);
    let all = audience(vec![owner()], &[w, world("other")], RESTRICTED);
    let bind = |rows| all.bind_model(&served, &Sources::Proved(rows), AT);
    let mut ids = [addressed.shown.row, plain.shown.row];
    ids.sort();
    assert_eq!(bind(vec![addressed.clone()]).unwrap().rows, ids);

    let mutations: [fn(&mut Source); 9] = [
        |s| s.shown.row = id("unknown"),
        |s| s.shown.place = world("other"),
        |s| s.shown.place.project = Axis::One(id("project")),
        |s| s.shown.written = Moment(26),
        |s| s.shown.level = PUBLIC,
        |s| s.to = None,
        |s| s.to.as_mut().unwrap().recipients[0] = id("someone-else"),
        |s| s.to.as_mut().unwrap().roles[0] = Name::new("test.role.other"),
        |s| s.to.as_mut().unwrap().excluded.clear(),
    ];
    for change in mutations {
        let mut altered = addressed.clone();
        change(&mut altered);
        assert_eq!(
            bind(vec![altered]).unwrap_err().word,
            judge_words::SOURCE_UNPROVED
        );
    }
    let altered = Source {
        shown: plain.shown,
        to: addressed.to,
    };
    let extra = Source {
        shown: shown("extra", w, 10, PUBLIC),
        to: None,
    };
    for invalid in [vec![altered], vec![extra.clone()], vec![plain, extra]] {
        assert_eq!(
            bind(invalid).unwrap_err().word,
            judge_words::SOURCE_UNPROVED
        );
    }

    let old = shown("versioned", w, 10, PUBLIC);
    let versions = Sources::unaddressed([old, shown("versioned", w, 20, RESTRICTED)]);
    let carried = Sources::unaddressed([old]);
    let bound = all.bind_model(&versions, &carried, AT).unwrap();
    assert_eq!(bound.rows, [old.row]);
    let limited = audience(vec![reader("limited", PUBLIC, &[w])], &[w], PUBLIC);
    assert_eq!(
        limited
            .bind_model(&versions, &carried, AT)
            .unwrap_err()
            .word,
        words::AUDIENCE_WIDER
    );
}
