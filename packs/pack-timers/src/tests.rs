//! The law of this pack: a timer is due when the core's Schedule would have its trigger due. The core's rule stands in
//! a crate a pack may not call, so this pack reckons for itself (`src/when.rs`), and here the two are held to be one
//! over generated times.

use crate::when;
use core_pack_api::decls::schedule::{Trigger, Weekday};
use core_pack_api::rows::scope::Moment;
use core_schedule::{TriggerRules, ZoneOffsets};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::select;
use std::sync::LazyLock;

/// Zones whose clocks change by an hour, by half an hour, by a whole day (Apia had no 30 December 2011), around a
/// month that moves through the year, and never; and one that is none.
const ZONES: [&str; 6] = [
    "Europe/Berlin",
    "Australia/Lord_Howe",
    "Pacific/Apia",
    "Africa/Casablanca",
    "Asia/Kolkata",
    "Nowhere/Else",
];
const DAY: i64 = 86_400;
/// The first of 2011 and of 2031, in Unix seconds.
const SPAN: (i64, i64) = (1_293_840_000, 1_924_992_000);

/// Each zone's rules over the span, in the form the core is handed them.
static RULES: LazyLock<Vec<(&str, ZoneOffsets)>> = LazyLock::new(|| {
    let known = ZONES.iter().filter(|name| when::zone_of(name).is_some());
    known.map(|name| (*name, rules(name))).collect()
});

fn rules(name: &str) -> ZoneOffsets {
    let zone = when::zone_of(name).expect("a zone of the list");
    let offset = |at| {
        zone.find_local_time_type(at)
            .expect("a time of the list")
            .ut_offset()
    };
    let mut offsets = vec![(SPAN.0, offset(SPAN.0))];
    for day in 0..(SPAN.1 - SPAN.0) / DAY {
        let (mut before, mut after) = (SPAN.0 + day * DAY, SPAN.0 + (day + 1) * DAY);
        let (old, new) = (offset(before), offset(after));
        if old == new {
            continue;
        }
        while after - before > 1 {
            let middle = (before + after) / 2;
            if offset(middle) == old {
                before = middle;
            } else {
                after = middle;
            }
        }
        offsets.push((after, new));
    }
    ZoneOffsets { offsets }
}

/// A moment of the span, in milliseconds: half of them in the two days before a change of some zone's clocks.
fn a_moment() -> impl Strategy<Value = u64> {
    let changes = RULES.iter().flat_map(|(_, rules)| &rules.offsets[1..]);
    let changes: Vec<i64> = changes.map(|(from, _)| *from).collect();
    let near = (select(changes), 0..2 * DAY * 1_000);
    prop_oneof![
        near.prop_map(|(change, before)| change * 1_000 - before),
        (SPAN.0 + 2 * DAY) * 1_000..(SPAN.1 - 17 * DAY) * 1_000,
    ]
    .prop_map(|at| u64::try_from(at).expect("after 1970"))
}

/// A trigger, and the moment it is armed at or has fired at. Its own moments lie near that one, on both sides.
fn a_trigger() -> impl Strategy<Value = (Trigger, Moment)> {
    a_moment().prop_flat_map(|now| {
        let near = (-9_000..9_000i64).prop_map(move |by| Moment(now.saturating_add_signed(by)));
        let every = (0..50u64, proptest::option::of(near.clone()));
        let wall = (
            0..26u8,
            0..62u8,
            select(&ZONES),
            vec(select(&Weekday::ALL), 0..4),
        );
        let trigger = prop_oneof![
            1 => near.prop_map(Trigger::At),
            2 => every.prop_map(|(period_ms, first)| Trigger::Every { period_ms, first }),
            5 => wall.prop_map(|(hour, minute, zone, days)| Trigger::Civil {
                hour,
                minute,
                zone: zone.to_string(),
                days,
            }),
        ];
        (trigger, Just(Moment(now)))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_096))]

    #[test]
    fn a_timer_is_due_when_the_core_would_have_it_due((trigger, now) in a_trigger()) {
        let zone = match &trigger {
            Trigger::Civil { zone, .. } => RULES.iter().find(|(name, _)| name == zone),
            _ => None,
        };
        let zone = zone.map(|(_, rules)| rules);
        let refused = trigger.refusal(zone.is_some()).is_some();
        prop_assert_eq!(when::refusal(&trigger).is_some(), refused);
        if refused {
            return Ok(());
        }
        // The core's first occurrence from now on, or the one after it when that one is now or past.
        let next = match trigger.first_due(now, zone) {
            Some(first) if first <= now => trigger.next_after(first, now, zone),
            first => first,
        };
        let kept = when::counted_from(trigger.clone(), now);
        prop_assert_eq!(when::next_after(&kept, now), next);
        // Fired at the very moment it is due, it is not due at that moment again.
        if let Some(due) = next {
            prop_assert_eq!(when::next_after(&kept, due), trigger.next_after(due, due, zone));
        }
    }
}

/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 7ad44faa8c8ab5774ce213d7067e7326d09e6bb55f34a5ad4e1b2ba418b935f5",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
