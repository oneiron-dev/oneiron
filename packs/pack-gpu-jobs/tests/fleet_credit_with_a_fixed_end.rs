//! The provider's credit of one project, account, period and unit: what is left of it, and which rent it allows.

use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::forms::RentTerms;
use pack_gpu_jobs::quote::Quote;
use pack_gpu_jobs::quote::credit::*;

const SCOPE: Scope<'static> = scope(["render", "fleet", "december", "cents"]);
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

const fn scope([project, account, period, unit]: [&str; 4]) -> Scope<'_> {
    Scope {
        project,
        account,
        period,
        unit,
    }
}

fn terms(rate: u64) -> RentTerms {
    RentTerms {
        class: "gpu".into(),
        region: "west".into(),
        rate,
        startup_ms: 200,
        teardown_ms: 100,
        rounding_ms: 100,
        provider_ends_box: true,
        quoted_at: NOW,
        kept_disk_rate: Some(5),
    }
}

fn entry(effect: &str, charge: Charge) -> Entry<'_> {
    let scope = SCOPE;
    Entry {
        scope,
        effect,
        charge,
    }
}

fn held(effect: &str, kind: Kind, bound: u64, vcpus: u32) -> Entry<'_> {
    entry(effect, Charge::Held { kind, bound, vcpus })
}

fn settled(effect: &str, at: u64, amount: u64) -> Entry<'_> {
    let at = Moment(at);
    entry(effect, Charge::Settled { at, amount })
}

fn unread(effect: &str, kind: Kind, cap: Option<u64>, vcpus: u32) -> Entry<'_> {
    entry(effect, Charge::Unreadable { kind, cap, vcpus })
}

/// The same book in any order and told twice gives one statement; a settled charge replaces its hold.
#[test]
fn credit_statement_in_one_unit() {
    let entries = [
        settled("earlier", 799, 20),
        unread("included", Kind::Own, None, 9),
        settled("included", 800, 17),
        settled("recent", 801, 7),
        held("recent", Kind::Independent, 30, 8),
        held("job", Kind::Own, 10, 1),
        held("other", Kind::Independent, 20, 2),
        held("disk", Kind::Retained, 4, 1),
        unread("capped", Kind::Independent, Some(5), 3),
    ];
    let told = statement(&SNAPSHOT, &entries, POLICY, NOW).unwrap();
    let parts = (told.spent, told.committed, told.independent, told.retained);
    assert_eq!(parts, (7, 10, 25, 4));
    assert_eq!((told.used_vcpus, told.free), (7, 11));
    for prefix in 0..=entries.len() {
        let replay = [&entries[..prefix], &entries].concat();
        let replay: Vec<_> = replay.into_iter().rev().collect();
        assert_eq!(statement(&SNAPSHOT, &replay, POLICY, NOW).unwrap(), told);
    }

    // 2,001 ms bill three seconds and one second of kept disk above the box's rate.
    let quote = Quote {
        amount: 11,
        span_ms: 2_001,
        ends_at: Moment(3_001),
    };
    let ask = |credit, rate| {
        let snapshot = Snapshot { credit, ..SNAPSHOT };
        let told = statement(&snapshot, &entries, POLICY, NOW).unwrap();
        allow(&told, SCOPE, &terms(rate), 1_000, 601, 3)
    };
    assert_eq!(ask(63, 3), Ok(quote));
    assert_eq!(ask(62, 3), Err(Denial::Funds));
    assert_eq!(
        ask(50, 0),
        Err(Denial::Funds),
        "overdrawn, even for nothing"
    );

    for (other, denial) in [
        (["train", "fleet", "december", "cents"], Denial::Scope),
        (["render", "other", "december", "cents"], Denial::Scope),
        (["render", "fleet", "january", "cents"], Denial::Scope),
        (["render", "fleet", "december", "tokens"], Denial::Unit),
        (["", "fleet", "december", "cents"], Denial::Scope),
        (["render", "fleet", "december", ""], Denial::Unit),
    ] {
        let scope = scope(other);
        let foreign = Entry {
            scope,
            ..settled("old", 800, 1)
        };
        assert_eq!(statement(&SNAPSHOT, &[foreign], POLICY, NOW), Err(denial));
        assert_eq!(allow(&told, scope, &terms(3), 1, 0, 1), Err(denial));
        if other.contains(&"") {
            let snapshot = Snapshot { scope, ..SNAPSHOT };
            assert_eq!(statement(&snapshot, &[], POLICY, NOW), Err(denial));
        }
    }
    for now in [Moment(899), Moment(1_001)] {
        assert_eq!(statement(&SNAPSHOT, &[], POLICY, now), Err(Denial::Stale));
    }
    let books: [(&[Entry], Denial); 5] = [
        (&[unread("x", Kind::Own, None, 9)], Denial::Unbounded),
        (
            &[settled("x", 800, 1), settled("x", 801, 1)],
            Denial::Conflict,
        ),
        (
            &[held("x", Kind::Own, 1, 2), held("x", Kind::Retained, 1, 2)],
            Denial::Conflict,
        ),
        (&[held("x", Kind::Own, u64::MAX, 0)], Denial::Overflow),
        (
            &[
                held("x", Kind::Own, 0, u32::MAX),
                held("y", Kind::Own, 0, 1),
            ],
            Denial::Overflow,
        ),
    ];
    for (book, denial) in books {
        assert_eq!(statement(&SNAPSHOT, book, POLICY, NOW), Err(denial));
    }
}

/// A rent ends a margin before the credit's period does, within the longest span, and takes free processors alone.
#[test]
fn margin_and_processor_limit() {
    let active = [held("other", Kind::Independent, 10, 4)];
    let ask = |max_span_ms, run, vcpus| {
        let policy = Policy {
            max_span_ms,
            ..POLICY
        };
        let told = statement(&SNAPSHOT, &active, policy, NOW).unwrap();
        allow(&told, SCOPE, &terms(3), run, 600, vcpus).map(|quote| quote.ends_at)
    };
    assert_eq!(ask(6_000, 4_000, 6), Ok(Moment(6_000)));
    for (span, run, vcpus, denial) in [
        (6_000, 4_000, 7, Denial::Quota),
        (6_000, 4_001, 6, Denial::End),
        (6_000, 4_000, u32::MAX, Denial::Overflow),
        (6_000, u64::MAX, 6, Denial::Overflow),
        (4_000, 3_001, 6, Denial::Span),
    ] {
        assert_eq!(ask(span, run, vcpus), Err(denial));
    }
    assert_eq!(ask(4_000, 3_000, 6), Ok(Moment(5_000)));
    let early = Snapshot {
        ends_at: Moment(999),
        ..SNAPSHOT
    };
    assert_eq!(statement(&early, &[], POLICY, NOW), Err(Denial::End));
}
