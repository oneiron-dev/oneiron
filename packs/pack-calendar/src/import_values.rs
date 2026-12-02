// PORTED FROM crates/oneiron/src/calendar/ingest/property_claims.rs @ fc850abbb26
//! The claim values one imported event carries, and their check before anything is written (old
//! `ingest/property_claims.rs` lines 21 to 26 and 137 to 219). Pure: a parsed event in, typed values out. The
//! reconciliation against the live claims (which to add, which to retract) reads rows and is the spine's; the
//! cap of 500 admissions for each pass (FIX 11997) is not carried (brief section 3, DROP).

use crate::calendar_error::CalendarError;
use crate::claim_checks::{check_attendee, check_bounded_text, check_meeting_link, check_rrule_text, check_series_master, check_wall_time};
use crate::claim_values::{CalendarSeriesMasterValue, CalendarTimeKind, CalendarTimeKindValue};
use crate::event_facts::CalendarClaimValue;
use crate::ics::ParsedVEvent;
use crate::series::{civil_rule, civil_start_key};

/// The property claims `event` carries, in the old order: time kind, wall time, zone, rule word for word and its
/// series master, each attendee, each meeting link.
#[must_use]
pub fn import_claim_values(event: &ParsedVEvent) -> Vec<CalendarClaimValue> {
    let p = &event.properties;
    let mut values = Vec::new();
    if let Some(kind) = p.time_kind {
        values.push(CalendarClaimValue::TimeKind(CalendarTimeKindValue { kind, busy_transparency: event.busy_transparency }));
    }
    if let Some(wall) = p.wall_time {
        values.push(CalendarClaimValue::WallTime(wall, p.wall_end));
    }
    if let Some(zone) = &p.timezone {
        values.push(CalendarClaimValue::Tz(zone.clone()));
    }
    if let Some(rrule) = &p.rrule {
        values.push(CalendarClaimValue::Rrule(rrule.clone()));
        let all_day = p.time_kind == Some(CalendarTimeKind::AllDay);
        let seed = match event.starts_at_utc {
            Some(start) => Some((start, rrule.clone(), p.timezone.as_deref().unwrap_or("UTC"))),
            // An all-day or floating series names civil time and no instant:
            // its master steps on the UTC carrier, where its date and floating
            // recurrence ids key too (FIX 16568).
            None if all_day || p.time_kind == Some(CalendarTimeKind::Floating) => {
                p.wall_time.and_then(civil_start_key).map(|start| (start, civil_rule(rrule, all_day), "UTC"))
            }
            None => None,
        };
        if let Some((dtstart_utc, rrule, tz)) = seed {
            values.push(CalendarClaimValue::SeriesMaster(CalendarSeriesMasterValue { rrule, dtstart_utc, tz: tz.to_owned() }));
        }
    }
    values.extend(p.attendees.iter().cloned().map(CalendarClaimValue::Attendee));
    values.extend(p.meeting_links.iter().cloned().map(CalendarClaimValue::MeetingLink));
    values
}

/// Every value of [`import_claim_values`] within its bounds, before its EVENT or any claim is written (old
/// `preflight`): one value out of bounds refuses the event whole.
pub fn check_import_values(values: &[CalendarClaimValue]) -> Result<(), CalendarError> {
    for value in values {
        match value {
            CalendarClaimValue::WallTime(start, end) => check_wall_time(start, end.as_ref())?,
            CalendarClaimValue::Tz(zone) => check_bounded_text(zone)?,
            CalendarClaimValue::Rrule(rule) => check_rrule_text(rule)?,
            CalendarClaimValue::SeriesMaster(master) => check_series_master(master)?,
            CalendarClaimValue::Attendee(attendee) => check_attendee(attendee)?,
            CalendarClaimValue::MeetingLink(link) => check_meeting_link(link)?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ics::parse_ics_feed;

    #[test]
    fn an_all_day_series_seeds_its_master_on_the_utc_carrier_fix_16568() {
        let text = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//example//test//EN\r\nBEGIN:VEVENT\r\nUID:all-day@example.com\r\n\
DTSTART;VALUE=DATE:20260105\r\nDTEND;VALUE=DATE:20260106\r\nRRULE:FREQ=DAILY;UNTIL=20260110;BYHOUR=9\r\n\
ATTENDEE;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED:mailto:a@example.com\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let feed = parse_ics_feed(text.as_bytes()).expect("parses");
        let values = import_claim_values(&feed.events[0]);
        assert!(values.contains(&CalendarClaimValue::Rrule("FREQ=DAILY;UNTIL=20260110;BYHOUR=9".into())), "the rule word for word");
        let master = values.iter().find_map(|value| match value {
            CalendarClaimValue::SeriesMaster(master) => Some(master.clone()),
            _ => None,
        });
        assert_eq!(
            master,
            Some(CalendarSeriesMasterValue { rrule: "FREQ=DAILY;UNTIL=20260110T000000Z".into(), dtstart_utc: 1_767_571_200, tz: "UTC".into() })
        );
        assert!(values.iter().any(|value| matches!(value, CalendarClaimValue::Attendee(_))));
        assert!(check_import_values(&values).is_ok());
        let long = vec![CalendarClaimValue::Tz("x".repeat(513))];
        assert!(check_import_values(&long).is_err(), "one value out of bounds refuses the event");
    }
}
