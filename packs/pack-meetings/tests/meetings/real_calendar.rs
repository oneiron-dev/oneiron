//! The real pack `calendar` (landed): its forms against this pack's copies of them, byte for byte, and the counted
//! attendee value read from a claim calendar itself wrote. The doors of the gate run with it through `super::vault`.

use super::{HOUR, home, put_event, scan, vault};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::ClaimBody;
use pack_calendar::forms as real;
use pack_meetings::calendar_forms as copy;
use serde::Serialize;

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn origin(o: real::OriginSaid) -> copy::OriginSaid {
    match o {
        real::OriginSaid::Dreamer => copy::OriginSaid::Dreamer,
        real::OriginSaid::Native => copy::OriginSaid::Native,
        real::OriginSaid::Imported => copy::OriginSaid::Imported,
    }
}

fn time_kind(t: real::TimeKindSaid) -> copy::TimeKindSaid {
    match t {
        real::TimeKindSaid::Absolute => copy::TimeKindSaid::Absolute,
        real::TimeKindSaid::Zoned => copy::TimeKindSaid::Zoned,
        real::TimeKindSaid::Floating => copy::TimeKindSaid::Floating,
        real::TimeKindSaid::AllDay => copy::TimeKindSaid::AllDay,
    }
}

fn status(s: real::StatusSaid) -> copy::StatusSaid {
    match s {
        real::StatusSaid::Confirmed => copy::StatusSaid::Confirmed,
        real::StatusSaid::Cancelled => copy::StatusSaid::Cancelled,
    }
}

fn basis(b: real::StatusBasis) -> copy::StatusBasis {
    match b {
        real::StatusBasis::ImportedCancel => copy::StatusBasis::ImportedCancel,
        real::StatusBasis::ImportedAbsence => copy::StatusBasis::ImportedAbsence,
        real::StatusBasis::Owner => copy::StatusBasis::Owner,
        real::StatusBasis::Booking => copy::StatusBasis::Booking,
    }
}

/// The copy's variants, each back to calendar's: a variant the copy alone has does not compile here.
fn copy_variants_back() -> [Vec<u8>; 4] {
    let o = |o: copy::OriginSaid| bytes(&match o { copy::OriginSaid::Dreamer => real::OriginSaid::Dreamer, copy::OriginSaid::Native => real::OriginSaid::Native, copy::OriginSaid::Imported => real::OriginSaid::Imported });
    let t = |t: copy::TimeKindSaid| bytes(&match t { copy::TimeKindSaid::Absolute => real::TimeKindSaid::Absolute, copy::TimeKindSaid::Zoned => real::TimeKindSaid::Zoned, copy::TimeKindSaid::Floating => real::TimeKindSaid::Floating, copy::TimeKindSaid::AllDay => real::TimeKindSaid::AllDay });
    let s = |s: copy::StatusSaid| bytes(&match s { copy::StatusSaid::Confirmed => real::StatusSaid::Confirmed, copy::StatusSaid::Cancelled => real::StatusSaid::Cancelled });
    let b = |b: copy::StatusBasis| bytes(&match b { copy::StatusBasis::ImportedCancel => real::StatusBasis::ImportedCancel, copy::StatusBasis::ImportedAbsence => real::StatusBasis::ImportedAbsence, copy::StatusBasis::Owner => real::StatusBasis::Owner, copy::StatusBasis::Booking => real::StatusBasis::Booking });
    [o(copy::OriginSaid::Imported), t(copy::TimeKindSaid::AllDay), s(copy::StatusSaid::Cancelled), b(copy::StatusBasis::Booking)]
}

fn wall(w: real::WallClock) -> copy::WallClock {
    let real::WallClock { y, mo, d, h, mi, s } = w;
    copy::WallClock { y, mo, d, h, mi, s }
}

fn attendee(a: &real::AttendeeSaid) -> copy::AttendeeSaid {
    let real::AttendeeSaid { who, role, partstat } = a.clone();
    copy::AttendeeSaid { who, role, partstat }
}

/// Calendar's `EventSeen` into the copy, field by field, both sides destructured whole: a field added, taken out or
/// renamed on either side does not compile, and one that changes its type or place changes the bytes.
fn event_seen(seen: &real::EventSeen) -> copy::EventSeen {
    let real::EventSeen { event, version, uid, revision, origin: o, summary, description, time_kind: t, free, start, end, span_utc, zone, rrule, exception_of, attendees, meeting_link, status: s, status_basis, proposed, passports, attendee_outside, status_said_at } = seen.clone();
    copy::EventSeen {
        event,
        version,
        uid,
        revision,
        origin: origin(o),
        summary,
        description,
        time_kind: time_kind(t),
        free,
        start: wall(start),
        end: end.map(wall),
        span_utc,
        zone,
        rrule,
        exception_of: exception_of.map(|real::ExceptionOf { master, original_start_utc }| copy::ExceptionOf { master, original_start_utc }),
        attendees: attendees.iter().map(attendee).collect(),
        meeting_link,
        status: status(s),
        status_basis: status_basis.map(basis),
        proposed,
        passports: passports
            .into_iter()
            .map(|real::PassportSeen { system, uid, revision, content_hash, outbound, seen_at, present, admitted }| copy::PassportSeen { system, uid, revision, content_hash, outbound, seen_at, present, admitted })
            .collect(),
        attendee_outside,
        status_said_at,
    }
}

/// Calendar's `EventSeen`, `AttendeeSaid`, `EventRef` (the asked form of `calendar.read`), `OccurrencesQuery` (the
/// asked form of `calendar.occurrences`) and every enum they hold encode byte for byte as this pack's copies of
/// them; calendar's `Occurrences` begins with the copy's bytes (its `civil`, added at its end, is not read here:
/// the pack takes an item's offset alone). Fails when either side changes a field, an order or a variant.
#[test]
fn calendars_own_forms_encode_byte_for_byte_as_the_packs_copies() {
    let id = |b: &[u8]| Id::of(core_pack_api::base::fingerprint::Purpose::new("meetings.real_vault_test"), &[b]);
    let at = real::WallClock { y: 2026, mo: 12, d: 3, h: 9, mi: 30, s: 15 };
    let said = real::EventSeen {
        event: id(b"event"),
        version: id(b"version"),
        uid: "uid-real-forms@example.com".into(),
        revision: 4,
        origin: real::OriginSaid::Imported,
        summary: "Quarterly review of the orchard lease".into(),
        description: "Bring the pruning figures".into(),
        time_kind: real::TimeKindSaid::Zoned,
        free: true,
        start: at,
        end: Some(real::WallClock { h: 10, ..at }),
        span_utc: Some((1_796_290_215, 1_796_293_814)),
        zone: Some("Europe/Berlin".into()),
        rrule: Some("FREQ=WEEKLY;BYDAY=MO".into()),
        exception_of: Some(real::ExceptionOf { master: id(b"master"), original_start_utc: 1_796_000_000 }),
        attendees: vec![
            real::AttendeeSaid { who: "mailto:ada@example.com".into(), role: "REQ-PARTICIPANT".into(), partstat: "ACCEPTED".into() },
            real::AttendeeSaid { who: "grace@example.org".into(), role: "OPT;x:y".into(), partstat: "NEEDS-ACTION".into() },
        ],
        meeting_link: Some("https://meet.example.com/orchard".into()),
        status: real::StatusSaid::Cancelled,
        status_basis: Some(real::StatusBasis::ImportedCancel),
        proposed: true,
        passports: vec![real::PassportSeen { system: "caldav-example".into(), uid: "uid-real-forms@example.com".into(), revision: 2, content_hash: [7; 32], outbound: false, seen_at: 1_796_100_000, present: true, admitted: false }],
        attendee_outside: vec![true, false],
        status_said_at: Some(1_796_200_000),
    };
    let copied = event_seen(&said);
    assert_eq!(bytes(&said), bytes(&copied), "calendar.read's answer: EventSeen to its end");
    let read: copy::EventSeen = postcard::from_bytes(&bytes(&said)).expect("calendar's answer reads in the copy");
    assert_eq!(read, copied, "and reads back field for field");
    for a in &said.attendees {
        assert_eq!(bytes(a), bytes(&attendee(a)), "AttendeeSaid");
    }
    let enums = [bytes(&said.origin), bytes(&real::TimeKindSaid::AllDay), bytes(&said.status), bytes(&real::StatusBasis::Booking)];
    let copies = [bytes(&origin(said.origin)), bytes(&time_kind(real::TimeKindSaid::AllDay)), bytes(&status(said.status)), bytes(&basis(real::StatusBasis::Booking))];
    assert_eq!(enums, copies, "each enum, one variant each way");
    assert_eq!(copy_variants_back(), copies, "the copy's variants back to calendar's");
    let event = id(b"event");
    assert_eq!(bytes(&real::EventRef { event }), bytes(&pack_meetings::forms::EventRef { event }), "calendar.read's asked form");
    let query = real::OccurrencesQuery { event: Some(event), from_utc: 1_796_290_215, to_utc: 1_796_293_814, zone: "UTC".into(), cursor: Some(vec![1, 2, 3]) };
    let real::OccurrencesQuery { event: e, from_utc, to_utc, zone, cursor } = query.clone();
    assert_eq!(bytes(&query), bytes(&copy::OccurrencesQuery { event: e, from_utc, to_utc, zone, cursor }), "calendar.occurrences' asked form");
    let instant = |utc: u64| real::InstantSeen { utc, wall: at, offset_minutes: 60 };
    let answer = real::Occurrences {
        zone: "UTC".into(),
        items: vec![real::OccurrenceSeen { event, start: instant(1_796_290_215), end: instant(1_796_293_814), all_day: false }],
        next: None,
        civil: Vec::new(),
    };
    let copied = copy::Occurrences {
        zone: answer.zone.clone(),
        items: answer
            .items
            .iter()
            .map(|&real::OccurrenceSeen { event, start, end, all_day }| {
                let seen = |real::InstantSeen { utc, wall: w, offset_minutes }: real::InstantSeen| copy::InstantSeen { utc, wall: wall(w), offset_minutes };
                copy::OccurrenceSeen { event, start: seen(start), end: seen(end), all_day }
            })
            .collect(),
        next: answer.next.clone(),
    };
    assert!(bytes(&answer).starts_with(&bytes(&copied)), "calendar.occurrences' answer begins with the copy's bytes");
    let read: copy::Occurrences = postcard::from_bytes(&bytes(&answer)).expect("calendar's answer reads in the copy");
    assert_eq!(read, copied, "the copy reads calendar's answer to its prefix");
}

/// The counted attendee value `<n>:<role><m>:<partstat><address as said>` read from the `calendar.attendee` claims
/// the REAL pack wrote at `calendar.event.put`: one claim for each attendee, each the copy's `claim_value` of the
/// attendee `calendar.read` answers.
#[test]
fn the_counted_attendee_value_is_read_from_a_claim_the_real_calendar_wrote() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-counted", 3 * HOUR, &["mailto:guest-0001@example.com", "guest-0002@example.org"]);
    let seen: copy::EventSeen = vault.owner(pack_calendar::verbs::READ, &pack_meetings::forms::EventRef { event }, home());
    let mut expected: Vec<String> = seen.attendees.iter().map(copy::AttendeeSaid::claim_value).collect();
    let now = core_pack_api::rows::scope::Moment(vault.now());
    let mut written: Vec<String> = scan(&mut vault)
        .into_iter()
        .filter(|(_, row)| row.kind == pack_calendar::kinds::ATTENDEE)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|claim| claim.subject.0 == event && claim.believed_at(now))
        .map(|claim| claim.value)
        .collect();
    expected.sort();
    written.sort();
    assert_eq!(expected.len(), 2, "two attendees read");
    assert_eq!(written, expected, "calendar's own claims hold the counted value the copy forms");
    assert!(written.contains(&"15:req-participant12:needs-actionmailto:guest-0001@example.com".to_string()), "{written:?}");
}

/// Sentence 1 by calendar's OWN rule for the vault's own address: an account attached at the event's place with its
/// own address makes an attendee with that address (bare, other case) the vault's own, so the event with the Owner
/// and that address alone is no meeting, nothing of this pack is armed or written about it; the same event with an
/// attendee outside the vault is a meeting. (Attaching arms calendar's pull; no wire is filled, and none is needed.)
#[test]
fn an_attendee_at_an_attached_accounts_own_address_is_the_vaults_own_and_makes_no_meeting() {
    use super::{MeetingSeen, MeetingReason, owner_hex, verbs, watch_of};
    let mut vault = vault();
    let attach = real::AccountArgs {
        connector: core_pack_api::base::register::Name::new("calendar-wire-example"),
        system: "caldav-example".into(),
        calendar: "/calendars/owner-0001/".into(),
        read_only: true,
        own_address: Some("mailto:owner-0001@example.com".into()),
    };
    let _: Id = vault.owner(pack_calendar::verbs::ACCOUNT_ATTACH, &attach, home());
    let owner = owner_hex(&mut vault);
    let own = put_event(&mut vault, "uid-own-address", 3 * HOUR, &[owner.as_str(), "Owner-0001@Example.com"]);
    let outside = put_event(&mut vault, "uid-own-and-outside", 3 * HOUR, &["Owner-0001@Example.com", "attendee-b@example.org"]);
    vault.ticks(3);
    let seen: copy::EventSeen = vault.owner(pack_calendar::verbs::READ, &pack_meetings::forms::EventRef { event: own }, home());
    assert_eq!(seen.attendee_outside, vec![false, false], "calendar counts both as the vault's own");
    let meeting: MeetingSeen = vault.owner(verbs::IS_MEETING, &pack_meetings::forms::EventRef { event: own }, home());
    assert_eq!((meeting.meeting, meeting.reasons), (false, vec![]), "the vault's own alone is no meeting");
    assert!(watch_of(&mut vault, own).is_none(), "nothing armed");
    let marker = own.to_stored();
    let about: Vec<_> = scan(&mut vault).into_iter().filter(|(key, row)| row.kind.as_str().starts_with("meetings.") && (key.key.starts_with(&marker) || row.body.windows(marker.len()).any(|w| w == marker))).collect();
    assert!(about.is_empty(), "no row of this pack is about it: {about:?}");
    let meeting: MeetingSeen = vault.owner(verbs::IS_MEETING, &pack_meetings::forms::EventRef { event: outside }, home());
    assert_eq!((meeting.meeting, meeting.reasons), (true, vec![MeetingReason::Attendee]), "an attendee outside makes a meeting");
}
