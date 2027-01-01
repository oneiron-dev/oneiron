//! What a hold may stand under (CS-3), and the one window of the vault's own cap on cash (CS-8).

use super::made_up::*;
use crate::body::cash::month_of;
use crate::forms::{Revision, stored};
use crate::ledger::held_under;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{GrantBasis, GrantId};
use core_pack_api::gate_facts::LeaseSeen;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;

/// A hold for a choice made under one grant and two rows of the Owner's stands under exactly these.
#[test]
fn a_hold_stands_under_what_was_approved_and_nothing_else() {
    let row = |name: &str, version: &str| Revision {
        row: stored::policy(&id(name), 1),
        version: id(version),
    };
    let mut approved = vec![row("one", "1"), row("two", "1")];
    approved.sort_by(|a, b| a.row.cmp(&b.row));
    let basis = GrantBasis::Explicit {
        grant: GrantId(id("grant")),
        giver: None,
    };
    let said = |under: &[&str], rows: &[Revision], basis: &GrantBasis| {
        let held = LeaseSeen {
            line: id("line"),
            generation: 1,
            hold: id("hold"),
            take: 1,
            amount: 100,
            unit: Name::new("unit.usd_micro"),
            payer: id("payer"),
            person: id("person"),
            account: "account".into(),
            provider: "provider".into(),
            under: under.iter().map(|one| id(one)).collect(),
            restrictions: rows
                .iter()
                .map(|one| (one.row.clone(), one.version))
                .collect(),
            own: true,
        };
        held_under(&held, basis, &approved)
    };
    assert!(said(&["grant"], &approved, &basis));
    let back: Vec<Revision> = approved.iter().rev().cloned().collect();
    assert!(
        said(&["grant"], &back, &basis),
        "the order is no part of it"
    );
    for under in [&[][..], &["another"], &["grant", "another"]] {
        assert!(!said(under, &approved, &basis), "{under:?}");
    }
    let of = |last: Revision| vec![approved[0].clone(), last];
    let more = [&approved[..], &[row("three", "1")]].concat();
    let other = Revision {
        version: id("2"),
        ..approved[1].clone()
    };
    for rows in [
        Vec::new(),
        approved[..1].to_vec(),
        more,
        of(other),
        of(approved[0].clone()),
    ] {
        assert!(!said(&["grant"], &rows, &basis), "{rows:?}");
    }
    // An Owner's own act stands under no grant, and under nobody else's.
    assert!(said(&[], &approved, &GrantBasis::None));
    assert!(!said(&["another"], &approved, &GrantBasis::None));
}

/// The window starts with the month in UTC, whatever was opened when: every moment of one month has the same.
#[test]
fn the_cap_on_cash_counts_by_the_month() {
    const DAY: u64 = 86_400_000;
    // The first of January 1970, of March 2000 (a leap year of a century), of January and of February 2027.
    for (first, days) in [
        (0, 31),
        (11_017, 31),
        (20_819, 31),
        (20_850, 28),
        (21_609, 31),
    ] {
        let start = Moment(first * DAY);
        for at in [start.0, start.0 + 1, start.0 + days * DAY - 1] {
            assert_eq!(month_of(Moment(at)), start, "{at}");
        }
        assert!(month_of(Moment(start.0 + days * DAY)) > start);
    }
    assert!(month_of(NOW) <= NOW);
}
