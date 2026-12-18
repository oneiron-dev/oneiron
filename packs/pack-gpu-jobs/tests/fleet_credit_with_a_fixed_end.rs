use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::forms::RentTerms;
use pack_gpu_jobs::quote::Quote;
use pack_gpu_jobs::quote::credit::{
    Charge, Denial, Entry, Kind, Policy, Scope, Snapshot, allow, statement,
};

const SCOPE: Scope<'static> = Scope {
    project: "render",
    account: "fleet",
    period: "december",
    unit: "cents",
};
const NOW: Moment = Moment(1_000);
const SNAPSHOT: Snapshot<'static> = Snapshot {
    scope: SCOPE,
    as_of: Moment(900),
    through: Moment(800),
    ends_at: Moment(7_000),
    credit: 63,
    vcpu_cap: 10,
};
const POLICY: Policy = Policy {
    max_age_ms: 100,
    margin_ms: 1_000,
    max_span_ms: 6_000,
    floor: 6,
};

fn terms() -> RentTerms {
    RentTerms {
        class: "gpu".into(),
        region: "west".into(),
        rate: 3,
        startup_ms: 200,
        teardown_ms: 100,
        rounding_ms: 100,
        provider_ends_box: true,
        quoted_at: NOW,
        kept_disk_rate: Some(5),
    }
}

fn held(effect: &str, kind: Kind, bound: u64, vcpus: u32) -> Entry<'_> {
    Entry {
        scope: SCOPE,
        effect,
        charge: Charge::Held { kind, bound, vcpus },
    }
}

fn settled(effect: &str, at: u64, amount: u64) -> Entry<'_> {
    Entry {
        scope: SCOPE,
        effect,
        charge: Charge::Settled {
            at: Moment(at),
            amount,
        },
    }
}

#[test]
fn credit_statement_in_one_unit() {
    let unknown = Entry {
        scope: SCOPE,
        effect: "included",
        charge: Charge::Unreadable {
            kind: Kind::Own,
            cap: None,
            vcpus: 9,
        },
    };
    let entries = [
        settled("earlier", 799, 20),
        unknown,
        settled("included", 800, 17),
        settled("recent", 801, 7),
        held("recent", Kind::Independent, 30, 8),
        held("job", Kind::Own, 10, 1),
        held("other", Kind::Independent, 20, 2),
        held("disk", Kind::Retained, 4, 1),
        Entry {
            scope: SCOPE,
            effect: "capped",
            charge: Charge::Unreadable {
                kind: Kind::Independent,
                cap: Some(5),
                vcpus: 3,
            },
        },
    ];
    let fold = |book: &[Entry<'_>]| statement(&SNAPSHOT, book, POLICY, NOW);
    let stmt = fold(&entries).unwrap();
    assert_eq!(stmt.credit, 63);
    assert_eq!(stmt.spent, 7);
    assert_eq!(stmt.committed, 10);
    assert_eq!(stmt.independent, 25);
    assert_eq!(stmt.retained, 4);
    assert_eq!(stmt.floor, 6);
    assert_eq!(stmt.used_vcpus, 7);
    assert_eq!(stmt.free, 11);

    // Reverse delivery after every possible prefix, from no replay to a full replay.
    for prefix in 0..=entries.len() {
        let mut replay = entries[..prefix].to_vec();
        replay.extend(entries.iter().rev());
        assert_eq!(fold(&replay).unwrap(), stmt);
    }

    // 2,001 ms bills three seconds plus one second of disk above the box rate.
    let exact = Quote {
        amount: 11,
        span_ms: 2_001,
        ends_at: Moment(3_001),
    };
    assert_eq!(allow(&stmt, SCOPE, &terms(), 1_000, 601, 3), Ok(exact));
    let short = Snapshot {
        credit: 62,
        ..SNAPSHOT
    };
    let room = statement(&short, &entries, POLICY, NOW).unwrap();
    assert_eq!(
        allow(&room, SCOPE, &terms(), 1_000, 601, 3),
        Err(Denial::Funds)
    );
    let deficit = Snapshot {
        credit: 50,
        ..SNAPSHOT
    };
    let overdrawn = statement(&deficit, &entries, POLICY, NOW).unwrap();
    assert_eq!(overdrawn.free, -2);
    let gratis = RentTerms { rate: 0, ..terms() };
    assert_eq!(
        allow(&overdrawn, SCOPE, &gratis, 1, 0, 0),
        Err(Denial::Funds)
    );

    for (scope, denial) in [
        (
            Scope {
                project: "",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (
            Scope {
                account: "",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (
            Scope {
                period: "",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (Scope { unit: "", ..SCOPE }, Denial::Unit),
    ] {
        let empty = Snapshot { scope, ..SNAPSHOT };
        assert_eq!(statement(&empty, &[], POLICY, NOW), Err(denial));
    }
    for (scope, denial) in [
        (
            Scope {
                project: "train",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (
            Scope {
                account: "other",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (
            Scope {
                period: "january",
                ..SCOPE
            },
            Denial::Scope,
        ),
        (
            Scope {
                unit: "tokens",
                ..SCOPE
            },
            Denial::Unit,
        ),
    ] {
        assert_eq!(
            fold(&[Entry {
                scope,
                ..settled("old", 800, 1)
            }]),
            Err(denial)
        );
        assert_eq!(allow(&stmt, scope, &terms(), 1, 0, 1), Err(denial));
    }
    for now in [Moment(899), Moment(1_001)] {
        assert_eq!(statement(&SNAPSHOT, &[], POLICY, now), Err(Denial::Stale));
    }
    assert_eq!(fold(&[unknown]), Err(Denial::Unbounded));
    assert_eq!(
        fold(&[settled("x", 800, 1), settled("x", 801, 1)]),
        Err(Denial::Conflict)
    );
    let conflict = [
        held("x", Kind::Own, 1, 2),
        settled("x", 800, 1),
        held("x", Kind::Retained, 1, 2),
    ];
    assert_eq!(fold(&conflict), Err(Denial::Conflict));
    assert_eq!(
        fold(&[held("max", Kind::Own, u64::MAX, 0)]),
        Err(Denial::Overflow)
    );
    let too_many = [
        held("a", Kind::Own, 0, u32::MAX),
        held("b", Kind::Independent, 0, 1),
    ];
    assert_eq!(fold(&too_many), Err(Denial::Overflow));
}

#[test]
fn margin_and_processor_limit() {
    let active = [held("other", Kind::Independent, 10, 4)];
    let stmt = statement(&SNAPSHOT, &active, POLICY, NOW).unwrap();
    assert_eq!(stmt.vcpu_cap, 10);
    assert_eq!(stmt.stop_at, Moment(6_000));
    let ask = |run, vcpus| allow(&stmt, SCOPE, &terms(), run, 600, vcpus);
    let fit = ask(4_000, 6).unwrap();
    assert_eq!(fit.span_ms, 5_000);
    assert_eq!(fit.ends_at, stmt.stop_at);
    assert_eq!(ask(4_000, 7), Err(Denial::Quota));
    assert_eq!(ask(4_001, 6), Err(Denial::End));
    assert_eq!(ask(4_000, u32::MAX), Err(Denial::Overflow));
    assert_eq!(ask(u64::MAX, 6), Err(Denial::Overflow));

    // The span limit now binds a full second before the cutoff.
    let shorter = Policy {
        max_span_ms: 4_000,
        ..POLICY
    };
    let limited = statement(&SNAPSHOT, &active, shorter, NOW).unwrap();
    let run = |ms| allow(&limited, SCOPE, &terms(), ms, 600, 6);
    assert_eq!(run(3_000).unwrap().span_ms, 4_000);
    assert_eq!(run(3_001), Err(Denial::Span));
    let early = Snapshot {
        ends_at: Moment(999),
        ..SNAPSHOT
    };
    assert_eq!(statement(&early, &[], POLICY, NOW), Err(Denial::End));
}
