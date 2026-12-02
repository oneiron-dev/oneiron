// PORTED FROM crates/oneiron/src/calendar/claims/codec.rs @ fc850abbb26
//! The text of each claim of an event: a claim's value is one string, and this is how each predicate writes and
//! reads it. Another pack that reads a claim of `calendar.*` reads these forms. Time is kept as it was said: the
//! wall time, the zone and the rule stand word for word (the design's CAL-I7).
//!
//! Old code: `crates/oneiron/src/calendar/claims/codec.rs` (the msgpack maps of each predicate). The fields and
//! their checks are kept (`claim_checks`); the carrier is a line of text instead of a map.

use core_pack_api::base::hex::{decode_vec, encode};
use crate::claim_values::{
    CalendarAttendeeValue, CalendarBusyTransparency, CalendarOrigin, CalendarSeriesExceptionValue, CalendarSeriesMasterValue, CalendarStatus, CalendarStatusBasis, CalendarStatusValue, CalendarSuccessorValue, CalendarTimeKind,
    CalendarTimeKindValue, CalendarWallTimeValue,
};
use crate::event_facts::CalendarClaimValue;
use crate::kinds;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::EntityId;

/// How one system knows an event. Whether it is admitted or waits is the claim's own approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassportValue {
    pub system: String,
    pub uid: String,
    pub revision: u32,
    pub content_hash: [u8; 32],
    /// True: this vault sent the revision.
    pub outbound: bool,
    pub seen_at: u64,
    pub present: bool,
}

/// One fact of an event, as its claim carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    Origin(CalendarOrigin),
    TimeKind(CalendarTimeKindValue),
    WallTime(CalendarWallTimeValue, Option<CalendarWallTimeValue>),
    Tz(String),
    Rrule(String),
    SeriesMaster(CalendarSeriesMasterValue),
    SeriesException(CalendarSeriesExceptionValue),
    Successor(CalendarSuccessorValue),
    Attendee(CalendarAttendeeValue),
    MeetingLink(String),
    Status(CalendarStatusValue),
    Passport(PassportValue),
}

fn wall(w: &CalendarWallTimeValue) -> String {
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", w.y, w.mo, w.d, w.h, w.mi, w.s)
}

fn read_wall(text: &str) -> Option<CalendarWallTimeValue> {
    let (date, time) = text.split_once('T')?;
    // The year may be negative: split the date from its end.
    let mut date = date.rsplitn(3, '-');
    let (d, mo, y) = (date.next()?.parse().ok()?, date.next()?.parse().ok()?, date.next()?.parse().ok()?);
    let mut time = time.splitn(3, ':');
    let (h, mi, s) = (time.next()?.parse().ok()?, time.next()?.parse().ok()?, time.next()?.parse().ok()?);
    Some(CalendarWallTimeValue { y, mo, d, h, mi, s })
}

/// One field written with its length in bytes before it, and what follows it.
fn counted(text: &str) -> Option<(&str, &str)> {
    let (length, rest) = text.split_once(':')?;
    let length: usize = length.parse().ok()?;
    rest.is_char_boundary(length).then(|| rest.split_at(length))
}

fn read_id(text: &str) -> Option<EntityId> {
    Id::from_stored(&decode_vec(text)?).map(EntityId)
}

impl Fact {
    /// The kind of the claim, which is its predicate.
    pub fn predicate(&self) -> Name {
        match self {
            Fact::Origin(_) => kinds::ORIGIN,
            Fact::TimeKind(_) => kinds::TIME_KIND,
            Fact::WallTime(..) => kinds::WALL_TIME,
            Fact::Tz(_) => kinds::TZ,
            Fact::Rrule(_) => kinds::RRULE,
            Fact::SeriesMaster(_) => kinds::SERIES_MASTER,
            Fact::SeriesException(_) => kinds::SERIES_EXCEPTION,
            Fact::Successor(_) => kinds::SUCCESSOR,
            Fact::Attendee(_) => kinds::ATTENDEE,
            Fact::MeetingLink(_) => kinds::MEETING_LINK,
            Fact::Status(_) => kinds::STATUS,
            Fact::Passport(_) => kinds::PASSPORT,
        }
    }

    /// The claim's value.
    pub fn text(&self) -> String {
        match self {
            Fact::Origin(origin) => origin.as_str().to_owned(),
            Fact::TimeKind(value) => format!("{};{}", value.kind.as_str(), value.busy_transparency.as_str()),
            Fact::WallTime(start, None) => wall(start),
            Fact::WallTime(start, Some(end)) => format!("{}/{}", wall(start), wall(end)),
            Fact::Tz(zone) => zone.clone(),
            Fact::Rrule(rule) => rule.clone(),
            Fact::SeriesMaster(value) => format!("{};{};{}", value.dtstart_utc, value.tz, value.rrule),
            Fact::SeriesException(value) => format!("{};{};{}", encode(&value.master_ref.0.to_stored()), value.original_start_utc, value.uid),
            Fact::Successor(value) => encode(&value.predecessor_ref.0.to_stored()),
            // The role and the status are a vendor's words and may hold any character: each is written with its
            // length in bytes before it, so no character of a field ends it (`15:REQ-PARTICIPANT8:ACCEPTEDwho`).
            Fact::Attendee(value) => format!("{}:{}{}:{}{}", value.role.len(), value.role, value.partstat.len(), value.partstat, value.who),
            Fact::MeetingLink(link) => link.clone(),
            Fact::Status(value) => format!("{};{};{}", value.status.as_str(), value.basis.as_str(), value.recorded_at),
            Fact::Passport(value) => format!(
                "{}\n{}\n{}\n{}\n{}\n{}\n{}",
                value.system,
                value.uid,
                value.revision,
                encode(&value.content_hash),
                if value.outbound { "out" } else { "in" },
                value.seen_at,
                if value.present { "present" } else { "absent" }
            ),
        }
    }

    /// Reads the value of a claim of `predicate`; `None` for a predicate that is not an event's, a text that is
    /// not its form, or a value that does not keep the rules of its claim (a reader then treats the fact as
    /// unreadable, never as absent). The rules are the ones a write checks (old `claims/codec.rs`: the decoder
    /// refused a wall time out of its ranges and a text that is empty, unbounded or holds a control character).
    pub fn read(predicate: &Name, text: &str) -> Option<Fact> {
        Fact::in_its_form(predicate, text).filter(Fact::keeps_its_rules)
    }

    /// True when the value keeps the rules of its claim, the ones a write checks.
    pub fn keeps_its_rules(&self) -> bool {
        use crate::claim_checks::{check_attendee, check_bounded_text, check_meeting_link, check_rrule_text, check_series_exception, check_series_master, check_wall_time};
        let kept = match self {
            Fact::WallTime(start, end) => check_wall_time(start, end.as_ref()),
            Fact::Tz(zone) => check_bounded_text(zone),
            Fact::Rrule(rule) => check_rrule_text(rule),
            Fact::SeriesMaster(value) => check_series_master(value),
            Fact::SeriesException(value) => check_series_exception(value),
            Fact::Attendee(value) => check_attendee(value),
            Fact::MeetingLink(link) => check_meeting_link(link),
            _ => Ok(()),
        };
        kept.is_ok()
    }

    /// The value as its text spells it, before the rules of its claim are asked.
    fn in_its_form(predicate: &Name, text: &str) -> Option<Fact> {
        let three = || {
            let mut parts = text.splitn(3, ';');
            Some((parts.next()?, parts.next()?, parts.next()?))
        };
        Some(if predicate == &kinds::ORIGIN {
            Fact::Origin(CalendarOrigin::parse(text)?)
        } else if predicate == &kinds::TIME_KIND {
            let (kind, transparency) = text.split_once(';')?;
            Fact::TimeKind(CalendarTimeKindValue { kind: CalendarTimeKind::parse(kind)?, busy_transparency: CalendarBusyTransparency::parse(transparency)? })
        } else if predicate == &kinds::WALL_TIME {
            match text.split_once('/') {
                Some((start, end)) => Fact::WallTime(read_wall(start)?, Some(read_wall(end)?)),
                None => Fact::WallTime(read_wall(text)?, None),
            }
        } else if predicate == &kinds::TZ {
            Fact::Tz(text.to_owned())
        } else if predicate == &kinds::RRULE {
            Fact::Rrule(text.to_owned())
        } else if predicate == &kinds::SERIES_MASTER {
            let (dtstart, tz, rrule) = three()?;
            Fact::SeriesMaster(CalendarSeriesMasterValue { rrule: rrule.to_owned(), dtstart_utc: dtstart.parse().ok()?, tz: tz.to_owned() })
        } else if predicate == &kinds::SERIES_EXCEPTION {
            let (master, original, uid) = three()?;
            Fact::SeriesException(CalendarSeriesExceptionValue { master_ref: read_id(master)?, uid: uid.to_owned(), original_start_utc: original.parse().ok()? })
        } else if predicate == &kinds::SUCCESSOR {
            Fact::Successor(CalendarSuccessorValue { predecessor_ref: read_id(text)? })
        } else if predicate == &kinds::ATTENDEE {
            let (role, rest) = counted(text)?;
            let (partstat, who) = counted(rest)?;
            Fact::Attendee(CalendarAttendeeValue { who: who.to_owned(), role: role.to_owned(), partstat: partstat.to_owned() })
        } else if predicate == &kinds::MEETING_LINK {
            Fact::MeetingLink(text.to_owned())
        } else if predicate == &kinds::STATUS {
            let (status, basis, recorded_at) = three()?;
            Fact::Status(CalendarStatusValue { status: CalendarStatus::parse(status)?, basis: CalendarStatusBasis::parse(basis)?, recorded_at: recorded_at.parse().ok()? })
        } else if predicate == &kinds::PASSPORT {
            let lines: Vec<&str> = text.split('\n').collect();
            let [system, uid, revision, hash, direction, seen_at, present] = lines.as_slice() else { return None };
            let outbound = match *direction {
                "out" => true,
                "in" => false,
                _ => return None,
            };
            let present = match *present {
                "present" => true,
                "absent" => false,
                _ => return None,
            };
            Fact::Passport(PassportValue { system: (*system).to_owned(), uid: (*uid).to_owned(), revision: revision.parse().ok()?, content_hash: decode_vec(hash)?.try_into().ok()?, outbound, seen_at: seen_at.parse().ok()?, present })
        } else {
            return None;
        })
    }

    /// The fact as the reduction of an event's claims reads it (`event_facts`).
    pub fn projected(&self) -> CalendarClaimValue {
        match self.clone() {
            Fact::Origin(origin) => CalendarClaimValue::Origin(origin),
            Fact::TimeKind(value) => CalendarClaimValue::TimeKind(value),
            Fact::WallTime(start, end) => CalendarClaimValue::WallTime(start, end),
            Fact::Tz(zone) => CalendarClaimValue::Tz(zone),
            Fact::Rrule(rule) => CalendarClaimValue::Rrule(rule),
            Fact::SeriesMaster(value) => CalendarClaimValue::SeriesMaster(value),
            Fact::SeriesException(value) => CalendarClaimValue::SeriesException(value),
            Fact::Successor(_) => CalendarClaimValue::Other,
            Fact::Attendee(value) => CalendarClaimValue::Attendee(value),
            Fact::MeetingLink(link) => CalendarClaimValue::MeetingLink(link),
            Fact::Status(value) => CalendarClaimValue::Status(value.status),
            Fact::Passport(value) => CalendarClaimValue::Passport { system: value.system, uid: value.uid, live: value.present },
        }
    }
}
