// PORTED FROM crates/oneiron/src/booking/conversion/ux.rs and conversion/policy.rs lines 1 to 70 @ fc850abbb26
//! What the public page shows of a solve, and how: the shortlist, the intake in two steps, times in two zones, the
//! message a host pastes, and the extra step after repeated no-shows. The owner's numbers are one plain value,
//! [`ConversionPolicy`]; how its rows narrow by scope is the Setting's (G80).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::civil_time::ZoneRules;
use crate::refusal::BookingRefusal;
use crate::snippet_links::snippet_links;
use crate::solver::{RankedSlot, SlotMask};

/// The longest intake field name.
pub const INTAKE_FIELD_NAME_MAX_BYTES: usize = 64;
/// The longest introduction of a pasted message.
pub const SNIPPET_INTRODUCTION_MAX_BYTES: usize = 4_096;
/// The longest label of a pasted message's page link.
pub const SNIPPET_LINK_LABEL_MAX_BYTES: usize = 256;
/// The longest reminder lead: 366 days.
pub const MAX_REMINDER_LEAD_SECS: u64 = 366 * 86_400;

/// The owner's numbers for the public page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversionPolicy {
    pub max_visible_slots: usize,
    pub max_preconfirm_fields: usize,
    pub max_total_fields: usize,
    pub max_snippet_times: usize,
    pub repeat_no_show_at: usize,
    /// Strictly descending, each 1 second to 366 days.
    pub reminder_leads_secs: Vec<u64>,
}

impl Default for ConversionPolicy {
    fn default() -> Self {
        Self {
            max_visible_slots: 5,
            max_preconfirm_fields: 3,
            max_total_fields: 16,
            max_snippet_times: 2,
            repeat_no_show_at: 2,
            reminder_leads_secs: vec![86_400, 7_200],
        }
    }
}

impl ConversionPolicy {
    /// # Errors
    /// `InvalidConfig` for a zero bound or leads out of range or out of order.
    pub fn validate(&self) -> Result<(), BookingRefusal> {
        if self.max_visible_slots == 0
            || self.max_snippet_times == 0
            || self.repeat_no_show_at == 0
            || self.reminder_leads_secs.iter().any(|lead| *lead == 0 || *lead > MAX_REMINDER_LEAD_SECS)
            || !self.reminder_leads_secs.windows(2).all(|pair| pair[0] > pair[1])
        {
            return Err(BookingRefusal::InvalidConfig("malformed booking conversion policy".to_owned()));
        }
        Ok(())
    }
}

fn invalid_config() -> BookingRefusal {
    BookingRefusal::InvalidConfig("booking conversion request breaks its policy".to_owned())
}

/// The first slot recommended, the first `visible_count` shown, and how many more there are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shortlist {
    pub recommended: Option<RankedSlot>,
    pub visible: Vec<RankedSlot>,
    pub more_count: usize,
}

/// A ranked prefix of a solve. The slots must be the solver's order (rank down, then start, then end), each
/// non-empty with a finite rank; no slot is an empty answer.
///
/// # Errors
/// `InvalidConfig` for a count of zero or over the policy; `Surface` for slots not in the solver's order.
pub fn shortlist(slots: &[RankedSlot], visible_count: usize, policy: &ConversionPolicy) -> Result<Shortlist, BookingRefusal> {
    if policy.validate().is_err() || visible_count == 0 || visible_count > policy.max_visible_slots {
        return Err(invalid_config());
    }
    if slots.iter().any(|slot| slot.start_utc >= slot.end_utc || !slot.rank.is_finite())
        || slots.windows(2).any(|pair| {
            pair[0].rank < pair[1].rank
                || (pair[0].rank == pair[1].rank && (pair[0].start_utc, pair[0].end_utc) > (pair[1].start_utc, pair[1].end_utc))
        })
    {
        return Err(BookingRefusal::Surface("booking slots are not in the solver's order".to_owned()));
    }
    Ok(Shortlist {
        recommended: slots.first().cloned(),
        visible: slots.iter().take(visible_count).cloned().collect(),
        more_count: slots.len().saturating_sub(visible_count),
    })
}

/// The solved slot a link's hint names exactly, never a time guessed from the query.
#[must_use]
pub fn suggested_slot(slots: &[RankedSlot], start_utc: u64, end_utc: u64) -> Option<RankedSlot> {
    slots.iter().find(|slot| slot.start_utc == start_utc && slot.end_utc == end_utc).cloned()
}

/// The owner's intake fields split into the short step before the confirm and the rest after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeStages {
    pub before_confirm: Vec<String>,
    pub after_confirm: Vec<String>,
}

/// # Errors
/// `InvalidConfig` for counts over the policy, or a field name empty, over 64 bytes, not `[A-Za-z0-9_]` or repeated.
pub fn intake_stages(fields: &[String], before_confirm: usize, policy: &ConversionPolicy) -> Result<IntakeStages, BookingRefusal> {
    if policy.validate().is_err()
        || before_confirm > policy.max_preconfirm_fields
        || fields.len() < before_confirm
        || fields.len() > policy.max_total_fields
    {
        return Err(invalid_config());
    }
    let mut unique = BTreeSet::new();
    for field in fields {
        if field.is_empty()
            || field.len() > INTAKE_FIELD_NAME_MAX_BYTES
            || !field.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            || !unique.insert(field)
        {
            return Err(invalid_config());
        }
    }
    Ok(IntakeStages { before_confirm: fields[..before_confirm].to_vec(), after_confirm: fields[before_confirm..].to_vec() })
}

/// An instant as a wall time in a zone, `YYYY-MM-DD HH:MM`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZonedTime {
    pub utc: u64,
    pub zone: String,
    pub local: String,
}

/// # Errors
/// `Surface` for a zone the tables do not know: never a UTC label instead.
pub fn zoned_time(utc: u64, zone: &str, zones: &dyn ZoneRules) -> Result<ZonedTime, BookingRefusal> {
    let wall = zones.utc_to_wall(utc, zone).map_err(|_| BookingRefusal::Surface("invalid booking display zone".to_owned()))?;
    Ok(ZonedTime {
        utc,
        zone: zone.to_owned(),
        local: format!("{:04}-{:02}-{:02} {:02}:{:02}", wall.year, wall.month, wall.day, wall.hour, wall.minute),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeetingLocation {
    Remote,
    Physical,
}

/// The visitor's and the host's wall times, and whether the display is locked to the place: only an in-person
/// meeting may be locked; a remote one stays switchable.
///
/// # Errors
/// `InvalidConfig` for a lock on a remote meeting; `Surface` for an unknown zone.
pub fn display_zones(
    utc: u64,
    visitor_zone: &str,
    host_zone: &str,
    location: MeetingLocation,
    requested_lock: bool,
    zones: &dyn ZoneRules,
) -> Result<(ZonedTime, ZonedTime, bool), BookingRefusal> {
    if requested_lock && location != MeetingLocation::Physical {
        return Err(invalid_config());
    }
    Ok((zoned_time(utc, visitor_zone, zones)?, zoned_time(utc, host_zone, zones)?, requested_lock))
}

/// The host's own words around a pasted message.
#[derive(Debug, Clone, Copy)]
pub struct SnippetCopy<'a> {
    pub introduction: &'a str,
    pub link_label: &'a str,
}

/// One message ready to paste: the host's introduction, one Markdown link per chosen time, and the page link.
///
/// # Errors
/// `Surface` for missing or long copy or too many times; the refusals of `snippet_links`.
#[expect(clippy::too_many_arguments, reason = "the old function's arguments, plus the page size and the zone tables")]
pub fn slots_snippet(
    mask: &SlotMask,
    selected_starts_utc: &[u64],
    visitor_tz: &str,
    page_token: &str,
    public_page_url: &str,
    copy: SnippetCopy<'_>,
    policy: &ConversionPolicy,
    slots_page_size: usize,
    zones: &dyn ZoneRules,
) -> Result<String, BookingRefusal> {
    policy.validate()?;
    if selected_starts_utc.is_empty()
        || selected_starts_utc.len() > policy.max_snippet_times
        || copy.introduction.trim().is_empty()
        || copy.link_label.trim().is_empty()
        || copy.introduction.len() > SNIPPET_INTRODUCTION_MAX_BYTES
        || copy.link_label.len() > SNIPPET_LINK_LABEL_MAX_BYTES
    {
        return Err(BookingRefusal::Surface("booking snippet copy is missing or too large".to_owned()));
    }
    let links = snippet_links(mask, selected_starts_utc, visitor_tz, page_token, public_page_url, slots_page_size, zones)?;
    let mut lines = vec![copy.introduction.to_owned()];
    lines.extend(links.into_iter().map(|link| format!("[{}]({})", escape_markdown_label(&link.label), link.href)));
    lines.push(format!("[{}]({public_page_url})", escape_markdown_label(copy.link_label)));
    Ok(lines.join("\n"))
}

fn escape_markdown_label(value: &str) -> String {
    value.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]")
}

/// After repeated verified no-shows the owner may offer a confirm link; never a payment or a code imposed silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatNoShowOffer {
    Ordinary,
    ConfirmLink,
}

/// `verified_no_shows` counts only no-shows `calendar` recorded for this contact: silence, cancels and held calls
/// are no evidence.
#[must_use]
pub fn repeat_no_show_offer(verified_no_shows: usize, owner_enabled_confirm_link: bool, policy: &ConversionPolicy) -> RepeatNoShowOffer {
    if policy.validate().is_ok() && verified_no_shows >= policy.repeat_no_show_at && owner_enabled_confirm_link {
        RepeatNoShowOffer::ConfirmLink
    } else {
        RepeatNoShowOffer::Ordinary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::civil_time::test_zones::TestZones;

    fn slot(start_utc: u64, rank: f32) -> RankedSlot {
        RankedSlot { start_utc, end_utc: start_utc + 1_800, rank }
    }

    #[test]
    fn a_shortlist_is_a_prefix_of_the_solvers_order_within_the_policy() {
        let slots = [slot(10, 1.0), slot(0, 0.5), slot(20, 0.5)];
        let listed = shortlist(&slots, 2, &ConversionPolicy::default()).unwrap();
        assert_eq!((listed.visible.len(), listed.more_count, listed.recommended), (2, 1, Some(slot(10, 1.0))));
        assert!(shortlist(&slots, 6, &ConversionPolicy::default()).is_err());
        assert!(shortlist(&slots, 0, &ConversionPolicy::default()).is_err());
        assert!(matches!(shortlist(&[slot(20, 0.5), slot(0, 0.5)], 1, &ConversionPolicy::default()), Err(BookingRefusal::Surface(_))));
        assert!(shortlist(&[], 1, &ConversionPolicy::default()).unwrap().recommended.is_none());
        assert_eq!(suggested_slot(&slots, 0, 1_800), Some(slot(0, 0.5)));
        assert_eq!(suggested_slot(&slots, 0, 1_801), None);
    }

    #[test]
    fn intake_fields_split_at_the_confirm_and_bad_names_are_refused() {
        let fields: Vec<String> = ["name", "topic", "phone"].iter().map(|field| (*field).to_owned()).collect();
        let stages = intake_stages(&fields, 2, &ConversionPolicy::default()).unwrap();
        assert_eq!((stages.before_confirm.len(), stages.after_confirm.len()), (2, 1));
        assert!(intake_stages(&fields, 4, &ConversionPolicy::default()).is_err());
        let repeated = vec!["name".to_owned(), "name".to_owned()];
        assert!(intake_stages(&repeated, 1, &ConversionPolicy::default()).is_err());
        assert!(intake_stages(&["two words".to_owned()], 1, &ConversionPolicy::default()).is_err());
    }

    #[test]
    fn only_an_in_person_meeting_locks_its_zone_and_an_unknown_zone_is_never_utc() {
        let (visitor, host, locked) = display_zones(0, "Test/Plus9", "UTC", MeetingLocation::Physical, true, &TestZones).unwrap();
        assert_eq!((visitor.local.as_str(), host.local.as_str(), locked), ("1970-01-01 09:00", "1970-01-01 00:00", true));
        assert!(display_zones(0, "UTC", "UTC", MeetingLocation::Remote, true, &TestZones).is_err());
        assert!(zoned_time(0, "Nowhere/Else", &TestZones).is_err());
    }

    #[test]
    fn a_pasted_message_holds_the_hosts_words_the_times_and_the_page() {
        let mask = SlotMask {
            event_type: "intro".to_owned(),
            window_start_utc: 0,
            window_end_utc: 86_400,
            slots: vec![slot(32_400, 1.0)],
            flex_used: false,
            full_days: Vec::new(),
        };
        let url = "https://book.example.com/p/bkp_0123456789abcdef0123456789abcdef";
        let copy = SnippetCopy { introduction: "Pick a time:", link_label: "More [times]" };
        let message =
            slots_snippet(&mask, &[32_400], "UTC", "bkp_0123456789abcdef0123456789abcdef", url, copy, &ConversionPolicy::default(), 128, &TestZones)
                .unwrap();
        let lines: Vec<&str> = message.lines().collect();
        assert_eq!(lines[0], "Pick a time:");
        assert!(lines[1].starts_with("[1970-01-01 09:00 UTC (1970-01-01 09:00 UTC)](https://book.example.com/p/"));
        assert_eq!(lines[2], format!("[More \\[times\\]]({url})"));
        let blank = SnippetCopy { introduction: " ", link_label: "x" };
        assert!(slots_snippet(&mask, &[32_400], "UTC", "bkp_0123456789abcdef0123456789abcdef", url, blank, &ConversionPolicy::default(), 128, &TestZones).is_err());
    }

    #[test]
    fn repeated_no_shows_offer_a_confirm_link_only_when_the_owner_enabled_it() {
        let policy = ConversionPolicy::default();
        assert_eq!(repeat_no_show_offer(2, true, &policy), RepeatNoShowOffer::ConfirmLink);
        assert_eq!(repeat_no_show_offer(2, false, &policy), RepeatNoShowOffer::Ordinary);
        assert_eq!(repeat_no_show_offer(1, true, &policy), RepeatNoShowOffer::Ordinary);
        let mut unordered = policy;
        unordered.reminder_leads_secs = vec![7_200, 86_400];
        assert!(unordered.validate().is_err());
    }
}
