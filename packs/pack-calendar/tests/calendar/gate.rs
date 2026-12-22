//! One test per sentence of the pack's gate (the brief `calendar.md`, section 6), named as the sentence.

use crate::set_up::*;
use pack_calendar::forms::{EventPut};
use pack_calendar::{verbs};

/// The budget of a window read (the lead's ruling: a dense series is answered with a cursor, not refused): a series
/// that steps by the second, beside a plain one, ends the page where its step budget ended; the page holds what
/// was walked, its cursor names the next instant, and the resumed page repeats nothing. The same in busy.
#[test]
fn a_dense_series_beside_a_plain_one_ends_a_page_at_its_step_budget_with_a_cursor_and_the_resumed_page_repeats_nothing() {
    use pack_calendar::forms::{Busy, BusyQuery, Occurrences, OccurrencesQuery};
    let mut vault = opened();
    let plain = put(&mut vault, &standup()).event;
    // The rule reads as a rule, so the put takes it: the budget is the read's.
    let dense = put(&mut vault, &EventPut { rrule: Some("FREQ=SECONDLY".into()), ..timed("every-second-0001@example.com", "a tick", clock(2026, 3, 2, 9, 0), clock(2026, 3, 2, 9, 0)) });
    assert!(dense.created);
    let ask = |vault: &mut proofs_host::Vault, cursor: Option<Vec<u8>>| -> Occurrences { owner(vault, verbs::OCCURRENCES, &OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor }) };
    let first = ask(&mut vault, None);
    let cursor = first.next.clone().expect("the page ends at the dense series' budget and says where the next starts");
    let cut = u64::from_be_bytes(cursor[..8].try_into().expect("a cursor begins with the next page's first second"));
    assert!(cut > MARCH.0 && cut < MARCH.0 + 35 * 86_400, "inside the first slice: {cut}");
    assert!(first.items.iter().any(|item| item.event == plain && item.start.utc == 1_772_438_400), "the plain series' first stand-up is on the first page");
    assert!(first.items.len() > 1_000 && first.items.iter().all(|item| item.start.utc < cut), "what was walked, and nothing past the cut");
    let second = ask(&mut vault, Some(cursor.clone()));
    assert!(!second.items.is_empty() && second.items.iter().all(|item| item.start.utc >= cut), "the resumed page repeats nothing");
    assert!(second.next.is_some(), "and ends at its own budget");
    // A read that names the plain event alone is not cut by the dense one.
    let alone: Occurrences = owner(&mut vault, verbs::OCCURRENCES, &OccurrencesQuery { event: Some(plain), from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor: None });
    assert_eq!((alone.items.len(), alone.next), (5, None));
    let busy = |vault: &mut proofs_host::Vault, cursor: Option<Vec<u8>>| -> Busy { owner(vault, verbs::BUSY, &BusyQuery { from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), accounts: Vec::new(), cursor }) };
    let busy_first = busy(&mut vault, None);
    assert_eq!(busy_first.next, Some(cursor.clone()), "busy ends its page at the same instant");
    assert!(!busy_first.spans.is_empty() && busy_first.spans.iter().all(|span| span.end.utc < cut), "{:?}", busy_first.spans);
    let busy_second = busy(&mut vault, Some(cursor));
    assert!(busy_second.spans.iter().all(|span| span.start.utc >= cut), "the resumed page of busy repeats nothing");
}
