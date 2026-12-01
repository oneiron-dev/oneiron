// PORTED FROM crates/oneiron-records/src/booking/disclosure_rung.rs @ fc850abbb26
//! The calendar's disclosure rungs and their projection (old `oneiron-records` `booking/disclosure_rung.rs` lines
//! 11 to 230; the brief's row "Busy and the rungs" hands them from booking). Pure: rows in, the rung's rows out.
//! Not here: which rung an audience holds (the old standing grant and the surface ceiling decide who may: the
//! Gate's, need G36), and the `Slots` rung's mask (booking's solver).

use crate::series::TimeRange;
use core_pack_api::base::Id;

/// How much of a calendar one audience may see.
///
/// The ladder descends: `Full` discloses the most, `Nothing` the least. Compare
/// rungs with [`DisclosureRung::narrower`] — never with a derived `Ord`, whose
/// direction would read backwards against declaration order.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DisclosureRung {
    /// Event titles and details ("All event details").
    Full,
    /// Busy blocks with titles, but no bodies or attendees ("Event titles").
    Titles,
    /// Opaque intervals only ("Busy times").
    Busy,
    /// Derived bookable slots only; never events, never busy intervals (booking's projection).
    Slots,
    /// No rows.
    Nothing,
}

impl DisclosureRung {
    /// How much this rung discloses. Higher discloses more.
    const fn disclosure_level(self) -> u8 {
        match self {
            Self::Full => 4,
            Self::Titles => 3,
            Self::Busy => 2,
            Self::Slots => 1,
            Self::Nothing => 0,
        }
    }

    /// The rung that discloses less — the `min` every boundary clamp applies.
    #[must_use]
    pub const fn narrower(self, other: Self) -> Self {
        if other.disclosure_level() < self.disclosure_level() { other } else { self }
    }

    /// The pinned stored string for this rung.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Titles => "titles",
            Self::Busy => "busy",
            Self::Slots => "slots",
            Self::Nothing => "nothing",
        }
    }

    /// Parses a pinned rung string.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "full" => Some(Self::Full),
            "titles" => Some(Self::Titles),
            "busy" => Some(Self::Busy),
            "slots" => Some(Self::Slots),
            "nothing" => Some(Self::Nothing),
            _ => None,
        }
    }
}

/// One source event, as the read prepares it for projection: a projection form, never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRow {
    pub event_ref: Id,
    /// Half-open `[start_utc, end_utc)`.
    pub start_utc: u64,
    pub end_utc: u64,
    pub title: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub attendee_refs: Vec<Id>,
}

/// A `Titles`-rung row: interval and title, no body and no attendees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitledEventRow {
    pub event_ref: Id,
    pub start_utc: u64,
    pub end_utc: u64,
    pub title: Option<String>,
}

/// What a rung's read answers. Never source event bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RungProjection {
    Full(Vec<EventRow>),
    Titles(Vec<TitledEventRow>),
    /// Opaque half-open intervals, the event's identity dropped.
    Busy(Vec<TimeRange>),
    Nothing,
}

/// The rows of `events` at `rung`. Every arm below `Full` builds fresh redacted values rather than handing back
/// raw rows. `None` for `Slots`: that rung's mask is booking's solver's, never an empty answer read as "no
/// availability" (the old projection refused a missing mask).
#[must_use]
pub fn project_at_rung(events: &[EventRow], rung: DisclosureRung) -> Option<RungProjection> {
    Some(match rung {
        DisclosureRung::Full => RungProjection::Full(events.to_vec()),
        DisclosureRung::Titles => RungProjection::Titles(
            events
                .iter()
                .map(|row| TitledEventRow {
                    event_ref: row.event_ref,
                    start_utc: row.start_utc,
                    end_utc: row.end_utc,
                    title: row.title.clone(),
                })
                .collect(),
        ),
        DisclosureRung::Busy => RungProjection::Busy(
            events.iter().map(|row| TimeRange { start: row.start_utc, end: row.end_utc }).collect(),
        ),
        DisclosureRung::Slots => return None,
        DisclosureRung::Nothing => RungProjection::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    #[test]
    fn a_rung_below_full_drops_the_body_and_busy_drops_the_identity() {
        let id = Id::of(Purpose::new("calendar.test"), &[b"e"]);
        let row = EventRow {
            event_ref: id,
            start_utc: 10,
            end_utc: 20,
            title: Some("Dentist".into()),
            description: Some("Bring the forms".into()),
            location: Some("Main street".into()),
            attendee_refs: vec![id],
        };
        let rows = [row.clone()];
        assert_eq!(project_at_rung(&rows, DisclosureRung::Full), Some(RungProjection::Full(vec![row])));
        assert_eq!(
            project_at_rung(&rows, DisclosureRung::Titles),
            Some(RungProjection::Titles(vec![TitledEventRow { event_ref: id, start_utc: 10, end_utc: 20, title: Some("Dentist".into()) }]))
        );
        assert_eq!(project_at_rung(&rows, DisclosureRung::Busy), Some(RungProjection::Busy(vec![TimeRange { start: 10, end: 20 }])));
        assert_eq!(project_at_rung(&rows, DisclosureRung::Slots), None);
        assert_eq!(project_at_rung(&rows, DisclosureRung::Nothing), Some(RungProjection::Nothing));
        assert_eq!(DisclosureRung::Titles.narrower(DisclosureRung::Busy), DisclosureRung::Busy);
        assert_eq!(DisclosureRung::Busy.narrower(DisclosureRung::Full), DisclosureRung::Busy);
        let all = [DisclosureRung::Full, DisclosureRung::Titles, DisclosureRung::Busy, DisclosureRung::Slots, DisclosureRung::Nothing];
        assert!(all.iter().all(|rung| DisclosureRung::parse(rung.as_str()) == Some(*rung)));
    }
}
