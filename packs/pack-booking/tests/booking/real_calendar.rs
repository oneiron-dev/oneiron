//! The real pack `calendar` (landed): its forms against this pack's copies of them, byte for byte.

use pack_booking::calendar_forms as copy;
use pack_calendar::forms as real;
use core_pack_api::base::fingerprint::{Id, Purpose};
use serde::Serialize;

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn id(n: u8) -> Id {
    Id::of(Purpose::new("booking.forms_test"), &[&[n]])
}

/// One request and one answer of each verb of `calendar` this pack calls read the same bytes in calendar's own
/// form and in this pack's copy of it, and the verbs' names are calendar's.
#[test]
fn the_copies_of_calendars_forms_are_calendars_bytes_and_the_names_are_calendars() {
    assert_eq!(pack_booking::calendar::BUSY, pack_calendar::verbs::BUSY);
    assert_eq!(pack_booking::calendar::READ, pack_calendar::verbs::READ);
    assert_eq!(pack_booking::calendar::EVENT_PUT, pack_calendar::verbs::EVENT_PUT);
    assert_eq!(pack_booking::calendar::EVENT_CANCEL, pack_calendar::verbs::EVENT_CANCEL);
    assert_eq!(pack_booking::calendar::EVENT, pack_calendar::kinds::EVENT);

    let wall = |h: u8| (copy::WallClock { y: 2027, mo: 3, d: 8, h, mi: 30, s: 0 }, real::WallClock { y: 2027, mo: 3, d: 8, h, mi: 30, s: 0 });
    let put_copy = copy::EventPut {
        uid: Some("uid-1@booking.invalid".into()),
        origin: Some(copy::OriginSaid::Native),
        summary: "intro".into(),
        description: String::new(),
        time_kind: copy::TimeKindSaid::Absolute,
        free: false,
        start: wall(9).0,
        end: Some(wall(10).0),
        zone: None,
        rrule: None,
        exception_of: Some(copy::ExceptionOf { master: id(1), original_start_utc: 7 }),
        attendees: vec![copy::AttendeeSaid { who: "visitor-ada@example.com".into(), role: "req-participant".into(), partstat: "needs-action".into() }],
        meeting_link: Some("https://meet.example/x".into()),
        evidence: vec![id(2)],
    };
    let put_real = real::EventPut {
        uid: Some("uid-1@booking.invalid".into()),
        origin: Some(real::OriginSaid::Native),
        summary: "intro".into(),
        description: String::new(),
        time_kind: real::TimeKindSaid::Absolute,
        free: false,
        start: wall(9).1,
        end: Some(wall(10).1),
        zone: None,
        rrule: None,
        exception_of: Some(real::ExceptionOf { master: id(1), original_start_utc: 7 }),
        attendees: vec![real::AttendeeSaid { who: "visitor-ada@example.com".into(), role: "req-participant".into(), partstat: "needs-action".into() }],
        meeting_link: Some("https://meet.example/x".into()),
        evidence: vec![id(2)],
    };
    assert_eq!(bytes(&put_copy), bytes(&put_real), "calendar.event.put: the request");
    assert_eq!(bytes(&copy::EventPutOutput { event: id(3), revision: 4, created: true }), bytes(&real::EventPutOutput { event: id(3), revision: 4, created: true }), "calendar.event.put: the answer");
    assert_eq!(bytes(&copy::EventRef { event: id(3) }), bytes(&real::EventRef { event: id(3) }), "calendar.event.cancel and calendar.read: the request");

    let query_copy = copy::BusyQuery { from_utc: 10, to_utc: 20, zone: "UTC".into(), accounts: vec![id(5)], cursor: Some(vec![1, 2, 3]) };
    let query_real = real::BusyQuery { from_utc: 10, to_utc: 20, zone: "UTC".into(), accounts: vec![id(5)], cursor: Some(vec![1, 2, 3]) };
    assert_eq!(bytes(&query_copy), bytes(&query_real), "calendar.busy: the request");
    let instant = |utc: u64| (copy::InstantSeen { utc, wall: wall(9).0, offset_minutes: -60 }, real::InstantSeen { utc, wall: wall(9).1, offset_minutes: -60 });
    let busy_copy = copy::Busy { zone: "UTC".into(), spans: vec![copy::BusySpan { start: instant(10).0, end: instant(19).0 }], next: Some(vec![9]) };
    let busy_real = real::Busy { zone: "UTC".into(), spans: vec![real::BusySpan { start: instant(10).1, end: instant(19).1 }], next: Some(vec![9]) };
    assert_eq!(bytes(&busy_copy), bytes(&busy_real), "calendar.busy: the answer");

    let seen_real = real::EventSeen {
        event: id(3),
        version: id(6),
        uid: "uid-1@booking.invalid".into(),
        revision: 2,
        origin: real::OriginSaid::Native,
        summary: "intro".into(),
        description: "d".into(),
        time_kind: real::TimeKindSaid::Absolute,
        free: false,
        start: wall(9).1,
        end: Some(wall(10).1),
        span_utc: Some((100, 199)),
        zone: Some("UTC".into()),
        rrule: None,
        exception_of: None,
        attendees: vec![real::AttendeeSaid { who: "a@example.com".into(), role: "r".into(), partstat: "p".into() }],
        meeting_link: None,
        status: real::StatusSaid::Cancelled,
        status_basis: Some(real::StatusBasis::Booking),
        proposed: true,
        passports: vec![real::PassportSeen { system: "s".into(), uid: "u".into(), revision: 1, content_hash: [7; 32], outbound: true, seen_at: 5, present: true, admitted: false }],
        attendee_outside: vec![true],
        status_said_at: Some(77),
    };
    let seen_copy: copy::EventSeen = postcard::from_bytes(&bytes(&seen_real)).expect("the copy reads calendar's answer");
    assert_eq!(bytes(&seen_copy), bytes(&seen_real), "calendar.read: the answer");
    assert_eq!((seen_copy.span_utc, seen_copy.status, seen_copy.status_basis), (Some((100, 199)), copy::StatusSaid::Cancelled, Some(copy::StatusBasis::Booking)));
}
