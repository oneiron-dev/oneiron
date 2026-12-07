//! The pure parts and the declaration. Each ported rule is a property or a case named after it; the old file's
//! cases (`delivery_window/tests.rs`, FIX 4747) are among them.

use crate::body::band_of;
use crate::forms::{Unread, WaitBand, pace_fields as pf, window_fields as wf};
use crate::ladder::{Decision, Send, Span, Window, Zone, local_minute, members_of, more_restrictive, resolve};
use crate::pace::{PacedSend, rows_of};
use crate::repeat::{Earlier, RepeatKey, is_repeat};
use crate::{declaration, keys, member_words, sends};
use core_pack_api::{OutcomeKind, run_before};
use core_pack_api::decls::setting::{SetBy, Value};
use proptest::prelude::*;

/// A `Value::Map` of these fields: one member of a List key.
fn map_of(fields: &[(&str, Value)]) -> Value {
    Value::Map(fields.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect())
}
fn windows_of(value: Option<&Value>) -> Vec<Window> {
    members_of(value).0
}
fn int(n: i64) -> Value {
    Value::Int(n)
}
fn text(t: &str) -> Value {
    Value::Text(t.to_owned())
}
fn span_window(from: i64, to: i64) -> Value {
    map_of(&[(wf::FROM, int(from)), (wf::TO, int(to)), (wf::ZONE, text("UTC"))])
}
fn interrupt_at(now_s: u64) -> Send {
    Send { now_s, interrupts: true, ..Send::default() }
}
/// Seconds of a day's minute on day 0 (UTC).
fn at_minute(minute: u64) -> u64 {
    minute * 60
}

#[test]
fn the_declaration_has_five_normal_keys_one_read_verb_and_one_hook() {
    let d = declaration();
    assert_eq!(d.keys.len(), 5);
    assert!(d.keys.iter().all(|k| k.set_by != SetBy::Risky), "ruling (a): all five keys are NORMAL");
    assert_eq!(d.verbs.len(), 1);
    assert_eq!(d.hooks.len(), 1);
    assert!(d.kinds.is_empty() && d.jobs.is_empty(), "the pack keeps no row and arms no job");
    assert!(d.effects.is_empty(), "gate sentence 8: the pack declares no effect, so it reaches none of the four losses");
    let cooldown = d.keys.iter().find(|k| k.name == keys::REPEAT_COOLDOWN).unwrap();
    assert_eq!(cooldown.default, Value::Int(86_400), "CHOICE[deliv-5]: 24 hours");
}

/// The pack asks the power to run before each send verb it judges and nothing else: no verb's own power, no read.
/// The hook declares the one outcome its body returns (no note, no drop: G182, G33), so it can stop no act.
#[test]
fn the_pack_asks_only_to_run_before_the_two_send_verbs_and_its_hook_declares_only_going_on() {
    let d = declaration();
    let expected: std::collections::BTreeSet<_> = [run_before(&sends::CHANNELS_SEND), run_before(&sends::MAIL_SEND)].into_iter().collect();
    assert_eq!(d.grant_asked.powers.iter().cloned().collect::<std::collections::BTreeSet<_>>(), expected);
    assert_eq!(d.hooks[0].outcomes, vec![OutcomeKind::Continue]);
}

/// The strictest value of `delivery.window` (in force for a row that cannot be read and for a conflict) holds an
/// interrupt at every minute of the day: never "no window".
#[test]
fn the_strictest_window_holds_an_interrupt_at_every_minute() {
    let d = declaration();
    let window = d.keys.iter().find(|k| k.name == keys::WINDOW).unwrap();
    let windows = windows_of(Some(&window.strictest));
    for minute in 0..1440 {
        assert!(matches!(resolve(&interrupt_at(at_minute(minute) + 7), &windows).effective, Decision::Held { until_s: Some(_), .. }), "minute {minute}");
    }
}

#[test]
fn with_no_window_an_interrupt_goes_now() {
    let r = resolve(&interrupt_at(at_minute(23 * 60)), &[]);
    assert_eq!(r.effective, Decision::Now);
    assert!(!r.matched);
}

#[test]
fn an_ambient_send_is_never_held() {
    let windows = windows_of(Some(&Value::List(vec![span_window(22 * 60, 7 * 60)])));
    let send = Send { now_s: at_minute(23 * 60), interrupts: false, ..Send::default() };
    assert_eq!(resolve(&send, &windows).effective, Decision::Now);
}

#[test]
fn an_interrupt_is_held_to_the_latest_end_among_the_windows() {
    // The old `delivery_window/tests.rs` case: two quiet rows, the interrupt is held to the later end.
    let windows = windows_of(Some(&Value::List(vec![span_window(22 * 60, 6 * 60), span_window(21 * 60, 8 * 60)])));
    let now = at_minute(23 * 60);
    match resolve(&interrupt_at(now), &windows).effective {
        Decision::Held { until_s, .. } => assert_eq!(until_s, Some(at_minute(24 * 60 + 8 * 60))),
        other => panic!("held expected: {other:?}"),
    }
}

#[test]
fn a_quiet_form_is_taken_where_the_platform_has_one_unless_the_key_says_wait() {
    let windows = windows_of(Some(&Value::List(vec![span_window(22 * 60, 6 * 60)])));
    let mut send = Send { quiet_form: true, ..interrupt_at(at_minute(23 * 60)) };
    assert!(matches!(resolve(&send, &windows).effective, Decision::Quiet { .. }));
    send.wait_only = true;
    assert!(matches!(resolve(&send, &windows).effective, Decision::Held { .. }));
}

#[test]
fn a_person_who_picks_the_moment_is_not_held_and_the_row_is_still_named() {
    let windows = windows_of(Some(&Value::List(vec![span_window(22 * 60, 6 * 60)])));
    let send = Send { picked_by_sender: true, ..interrupt_at(at_minute(23 * 60)) };
    let r = resolve(&send, &windows);
    assert_eq!(r.effective, Decision::Now);
    assert!(r.matched && matches!(r.observed, Decision::Held { .. }), "DELIV-I4: the row stays as evidence");
}

#[test]
fn a_send_a_person_picked_is_judged_on_the_interrupt_rung_so_its_row_is_named() {
    // Old `outbound/window_door.rs`: a human-explicit send is evaluated on the interrupt rung, then let go.
    let windows = windows_of(Some(&Value::List(vec![span_window(22 * 60, 6 * 60)])));
    let send = Send { picked_by_sender: true, interrupts: false, ..interrupt_at(at_minute(23 * 60)) };
    let r = resolve(&send, &windows);
    assert_eq!(r.effective, Decision::Now);
    assert!(r.matched && matches!(r.observed, Decision::Held { until_s: Some(_), .. }), "{r:?}");
}

#[test]
fn of_two_holds_to_the_same_end_the_kind_ranks_before_the_reason() {
    // Old `restriction_rank`: end, source, predicate, reason. A quiet window outranks a channel window to the same end.
    let channel = map_of(&[(wf::FROM, int(0)), (wf::TO, int(600)), (wf::PLATFORM, text("mail")), (wf::REASON, text("z"))]);
    let quiet = map_of(&[(wf::FROM, int(0)), (wf::TO, int(600)), (wf::REASON, text("a"))]);
    let send = Send { platform: Some("mail".into()), ..interrupt_at(60) };
    match resolve(&send, &windows_of(Some(&Value::List(vec![channel, quiet])))).effective {
        Decision::Held { reason, .. } => assert_eq!(reason, "a"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_state_row_holds_only_while_its_state_is_active_with_no_known_end() {
    let asleep = map_of(&[(wf::STATES, Value::List(vec![text("asleep")])), (wf::STATED, Value::Bool(false))]);
    let windows = windows_of(Some(&Value::List(vec![asleep])));
    assert_eq!(resolve(&interrupt_at(0), &windows).effective, Decision::Now);
    let send = Send { active_states: vec!["asleep".into()], ..interrupt_at(0) };
    assert!(matches!(resolve(&send, &windows).effective, Decision::Held { until_s: None, .. }));
}

#[test]
fn an_inferred_state_opens_no_window_that_a_stated_row_closes() {
    // DELIV-I2: rows only add holds; an inferred row beside a stated one never lets the send through.
    let stated = span_window(22 * 60, 6 * 60);
    let inferred = map_of(&[(wf::STATES, Value::List(vec![text("asleep")])), (wf::STATED, Value::Bool(false))]);
    let windows = windows_of(Some(&Value::List(vec![stated, inferred])));
    let send = Send { active_states: vec!["asleep".into()], ..interrupt_at(at_minute(23 * 60)) };
    assert!(matches!(resolve(&send, &windows).effective, Decision::Held { .. }));
    let awake = interrupt_at(at_minute(23 * 60));
    assert!(matches!(resolve(&awake, &windows).effective, Decision::Held { until_s: Some(_), .. }));
}

#[test]
fn a_named_zone_is_read_at_its_carried_offset_with_the_nominal_end() {
    // Old `DoorClock::sample`: a zone that does not resolve falls back to the frozen offset; old
    // `retry_at_after_zoned` keeps the nominal end. 22:00 to 06:00 at +09:00; 13:30:30 UTC is 22:30:30 there.
    let w = map_of(&[(wf::FROM, int(22 * 60)), (wf::TO, int(6 * 60)), (wf::ZONE, text("Asia/Tokyo")), (wf::OFFSET, int(540))]);
    let windows = windows_of(Some(&Value::List(vec![w])));
    let now = at_minute(13 * 60 + 30) + 30;
    let end = |windows: &[Window]| match resolve(&interrupt_at(now), windows).effective {
        Decision::Held { until_s: Some(end), .. } => end,
        other => panic!("held to a known end expected: {other:?}"),
    };
    assert_eq!(end(&windows), now - 30 + 7 * 3_600 + 30 * 60, "the nominal end, at the minute's edge");
    // One end for one window whatever the zone's form: the same window at the fixed offset ends at the same edge.
    let fixed = map_of(&[(wf::FROM, int(22 * 60)), (wf::TO, int(6 * 60)), (wf::ZONE, text("+09:00"))]);
    assert_eq!(end(&windows_of(Some(&Value::List(vec![fixed])))), end(&windows));
    assert_eq!(resolve(&interrupt_at(at_minute(3 * 60)), &windows).effective, Decision::Now, "12:00 there");
}

/// A member that carries an `offset` and no `zone` is read at that offset, never as UTC. 22:00 to 06:00 at +09:00.
#[test]
fn a_member_with_an_offset_and_no_zone_is_read_at_that_offset() {
    let w = map_of(&[(wf::FROM, int(22 * 60)), (wf::TO, int(6 * 60)), (wf::OFFSET, int(540))]);
    let (windows, unread) = members_of(Some(&Value::List(vec![w])));
    assert!(unread.is_empty());
    assert!(matches!(resolve(&interrupt_at(at_minute(13 * 60 + 30)), &windows).effective, Decision::Held { until_s: Some(_), .. }), "22:30 there");
    assert_eq!(resolve(&interrupt_at(at_minute(23 * 60)), &windows).effective, Decision::Now, "08:00 there");
}

/// Old `outbound/window_door.rs`: with no usable local minute an interrupt is held, fail closed. A span whose zone
/// is a name with no `offset` holds with no known end, and the answer still names the member.
#[test]
fn a_span_whose_zone_resolves_to_no_minute_holds_an_interrupt_with_no_known_end_and_is_named() {
    let w = map_of(&[(wf::FROM, int(0)), (wf::TO, int(60)), (wf::ZONE, text("Europe/Somewhere")), (wf::REASON, text("night"))]);
    let (windows, unread) = members_of(Some(&Value::List(vec![w])));
    assert_eq!(unread, vec![Unread { from: Some(0), to: Some(60), reason: Some("night".into()), word: member_words::ZONE_NOT_RESOLVED }]);
    for now in [0, at_minute(600)] {
        assert_eq!(resolve(&interrupt_at(now), &windows).effective, Decision::Held { until_s: None, reason: "night".into() }, "at {now}");
    }
    let ambient = Send { interrupts: false, ..interrupt_at(0) };
    assert_eq!(resolve(&ambient, &windows).effective, Decision::Now, "an ambient send is never held");
}

/// A member that holds by a state alone needs no zone: a zone's name with no offset does not lose it.
#[test]
fn a_member_that_holds_by_a_state_alone_needs_no_zone_and_holds() {
    let w = map_of(&[(wf::STATES, Value::List(vec![text("asleep")])), (wf::ZONE, text("Europe/Somewhere"))]);
    let (windows, unread) = members_of(Some(&Value::List(vec![w])));
    assert!(unread.is_empty(), "{unread:?}");
    let asleep = Send { active_states: vec!["asleep".into()], ..interrupt_at(0) };
    assert!(matches!(resolve(&asleep, &windows).effective, Decision::Held { until_s: None, .. }));
}

#[test]
fn a_window_on_one_platform_holds_no_send_on_another() {
    let w = map_of(&[(wf::FROM, int(0)), (wf::TO, int(600)), (wf::PLATFORM, text("Slack-Chat"))]);
    let windows = windows_of(Some(&Value::List(vec![w])));
    let other = Send { platform: Some("mail".into()), ..interrupt_at(60) };
    assert_eq!(resolve(&other, &windows).effective, Decision::Now);
    let same = Send { platform: Some("slack_chat".into()), ..interrupt_at(60) };
    assert!(matches!(resolve(&same, &windows).effective, Decision::Held { .. }));
}

#[test]
fn a_member_that_does_not_read_restricts_nothing_and_is_named_with_its_word() {
    let list = Value::List(vec![
        span_window(0, 600),
        span_window(10, 10),
        span_window(1440, 5),
        map_of(&[(wf::FROM, int(5))]),
        map_of(&[(wf::STATES, Value::List(vec![text("dreaming")]))]),
        map_of(&[]),
    ]);
    let (windows, unread) = members_of(Some(&list));
    assert_eq!(windows.len(), 1);
    let named: Vec<_> = unread.iter().map(|u| (u.from, u.to, u.word.clone())).collect();
    assert_eq!(named, vec![
        (Some(10), Some(10), member_words::EMPTY_SPAN),
        (Some(1440), Some(5), member_words::MINUTE_OUT_OF_RANGE),
        (Some(5), None, member_words::UNREADABLE),
        (None, None, member_words::UNKNOWN_STATE),
        (None, None, member_words::UNREADABLE),
    ]);
}

#[test]
fn a_fixed_offset_moves_the_local_minute() {
    assert_eq!(Zone::parse("+09:00", None), Some(Zone::Fixed(540)));
    assert_eq!(Zone::parse("-05:30", Some(60)), Some(Zone::Fixed(-330)), "a fixed offset is read as it is");
    assert_eq!(Zone::parse("+14:00", None), Some(Zone::Fixed(840)));
    for mistyped in ["+-9:00", "+09:-5", "+14:59", "+15:00", "+0a:00", "+9:00"] {
        assert_eq!(Zone::parse(mistyped, None), None, "{mistyped} reads as no offset");
    }
    assert_eq!(local_minute(0, 540), 540);
    assert_eq!(local_minute(0, -330), 1440 - 330);
}

proptest! {
    /// The old `contains`: a wrapped span holds the minutes from `from` to midnight and from midnight to `to`.
    #[test]
    fn a_span_contains_exactly_its_minutes(from in 0u16..1440, to in 0u16..1440, minute in 0u16..1500) {
        prop_assume!(from != to);
        let span = Span::new(from, to).unwrap();
        let inside = minute < 1440 && if from < to { minute >= from && minute < to } else { minute >= from || minute < to };
        prop_assert_eq!(span.contains(minute), inside);
    }

    /// The old `retry_at_after`: the end lies after now, within a day, and its minute is the span's `to`.
    #[test]
    fn a_held_send_ends_at_the_spans_edge(from in 0u16..1440, to in 0u16..1440, minute in 0u16..1440, day in 0u64..1000) {
        prop_assume!(from != to);
        let span = Span::new(from, to).unwrap();
        let now = day * 86_400 + u64::from(minute) * 60;
        match span.nominal_end(now, minute) {
            None => prop_assert!(!span.contains(minute)),
            Some(end) => {
                prop_assert!(end > now && end - now <= 86_400);
                prop_assert_eq!(local_minute(end, 0), to);
            }
        }
    }

    /// The most restrictive wins: adding a window never turns a hold into a send now (the union is stricter).
    #[test]
    fn adding_a_window_never_lets_a_held_send_go(a in (0i64..1440, 0i64..1440), b in (0i64..1440, 0i64..1440), minute in 0u64..1440) {
        prop_assume!(a.0 != a.1 && b.0 != b.1);
        let one = windows_of(Some(&Value::List(vec![span_window(a.0, a.1)])));
        let two = windows_of(Some(&Value::List(vec![span_window(a.0, a.1), span_window(b.0, b.1)])));
        let send = interrupt_at(at_minute(minute));
        let (r1, r2) = (resolve(&send, &one), resolve(&send, &two));
        if let Decision::Held { until_s: Some(u1), .. } = r1.effective {
            match r2.effective {
                Decision::Held { until_s: Some(u2), .. } => prop_assert!(u2 >= u1),
                other => prop_assert!(false, "{:?}", other),
            }
        }
    }

    /// FIX 4747: a second send of the same thing inside the cooldown is a repeat; after it, it is not.
    #[test]
    fn a_repeat_inside_the_cooldown_is_dropped_and_after_it_goes(sent in 0u64..1_000_000, after in 0u64..200_000, cooldown in 1i64..100_000) {
        let now = sent + after;
        prop_assert_eq!(is_repeat(&[(Earlier::Left, sent)], now, cooldown), after < cooldown as u64);
    }

    /// The pace: with `sends` in the period the next waits until the oldest counted leaves it; fewer go now.
    #[test]
    fn a_send_over_a_pace_row_waits_until_the_period_lets_it(sends in 1i64..5, period in 60i64..100_000, earlier in proptest::collection::vec(0u64..100_000, 0..8)) {
        let row = map_of(&[(pf::PLATFORM, text("linkedin")), (pf::SENDS, int(sends)), (pf::PERIOD, int(period)), (pf::REASON, text("the platform's daily limit"))]);
        let rows = rows_of(Some(&Value::List(vec![row])));
        let now = 100_000u64;
        let send = PacedSend { platform: "linkedin".into(), ..PacedSend::default() };
        let inside = earlier.iter().filter(|at| **at > now - period as u64).count() as i64;
        let paced = crate::pace::paced(&rows, &send, &earlier, now);
        prop_assert_eq!(paced.is_some(), inside >= sends);
        if let Some((_, until)) = paced {
            prop_assert!(until > now && until <= now + period as u64);
        }
    }
}

fn decision(code: u8, end: u64) -> Decision {
    match code % 4 {
        0 => Decision::Now,
        1 => Decision::Quiet { reason: "q".into() },
        2 => Decision::Held { until_s: Some(end), reason: "h".into() },
        _ => Decision::Held { until_s: None, reason: "h".into() },
    }
}

proptest! {
    /// The old door: the carried decision and the live one merge to the more restrictive, whichever comes first.
    #[test]
    fn a_carried_and_a_live_decision_merge_to_the_more_restrictive(a in 0u8..4, b in 0u8..4, ea in 0u64..1000, eb in 0u64..1000) {
        let (x, y) = (decision(a, ea), decision(b, eb));
        let one = more_restrictive(x.clone(), y.clone());
        let other = more_restrictive(y.clone(), x.clone());
        let held_end = |d: &Decision| match d { Decision::Held { until_s, .. } => Some(until_s.unwrap_or(u64::MAX)), _ => None };
        prop_assert_eq!(held_end(&one), held_end(&other));
        if matches!(x, Decision::Held { .. }) || matches!(y, Decision::Held { .. }) {
            prop_assert!(matches!(one, Decision::Held { .. }), "a hold is never weakened");
        }
        if x == Decision::Now { prop_assert_eq!(&one, &y); }
    }
}

#[test]
fn a_send_that_failed_suppresses_nothing_and_one_in_flight_suppresses_whatever_the_time() {
    assert!(!is_repeat(&[(Earlier::DidNotLeave, 100)], 101, 86_400));
    assert!(is_repeat(&[(Earlier::InFlight, 0)], 10_000_000, 86_400));
}

#[test]
fn a_cooldown_of_zero_is_off_and_has_no_floor() {
    // CHOICE[deliv-floor]: no least value of 3,600 s; 0 turns the check off.
    assert!(!is_repeat(&[(Earlier::Left, 100), (Earlier::InFlight, 100)], 101, 0));
    assert!(is_repeat(&[(Earlier::Left, 100)], 101, 2), "a cooldown below 3,600 s is kept as set");
}

#[test]
fn an_empty_part_of_the_key_checks_no_repeat() {
    assert!(RepeatKey::new("mail", b"t", b"", "message").is_none());
    assert!(RepeatKey::new(" ", b"t", b"u", "message").is_none());
    assert!(RepeatKey::new("mail", b"t", b"u", "message").is_some());
}

#[test]
fn a_pace_row_applies_only_to_its_platform_address_standing_and_word_and_counts_a_gap() {
    let row = map_of(&[
        (pf::PLATFORM, text("mail")),
        (pf::ADDRESS, text("sender@example.com")),
        (pf::SENDS, int(100)),
        (pf::PERIOD, int(86_400)),
        (pf::GAP, int(60)),
        (pf::REASON, text("a young address sends slowly")),
    ]);
    let rows = rows_of(Some(&Value::List(vec![row])));
    let mine = PacedSend { platform: "mail".into(), from: "sender@example.com".into(), ..PacedSend::default() };
    let other = PacedSend { from: "other@example.com".into(), ..mine.clone() };
    assert_eq!(crate::pace::paced(&rows, &mine, &[970], 1_000).map(|(_, u)| u), Some(1_030));
    assert!(crate::pace::paced(&rows, &other, &[970], 1_000).is_none());
    assert!(crate::pace::paced(&rows, &mine, &[900], 1_000).is_none());
}

#[test]
fn a_pace_row_without_its_count_or_period_paces_nothing() {
    let rows = rows_of(Some(&Value::List(vec![
        map_of(&[(pf::PLATFORM, text("mail")), (pf::SENDS, int(0)), (pf::PERIOD, int(60))]),
        map_of(&[(pf::PLATFORM, text("mail")), (pf::SENDS, int(2))]),
    ])));
    assert!(rows.is_empty());
}

#[test]
fn a_wait_about_another_person_is_given_as_a_band() {
    assert_eq!(band_of(None), WaitBand::NoKnownEnd);
    assert_eq!(band_of(Some(60)), WaitBand::WithinAnHour);
    assert_eq!(band_of(Some(5 * 3_600)), WaitBand::WithinSixHours);
    assert_eq!(band_of(Some(20 * 3_600)), WaitBand::WithinADay);
    assert_eq!(band_of(Some(3 * 86_400)), WaitBand::Longer);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 0368ff57d32e0371124a03d333f72a0e5bbedc6eee8dfeaedad373a2381d046b");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
