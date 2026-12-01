// PORTED FROM crates/oneiron/src/calendar/query/facts.rs @ fc850abbb26
//! Lane admission and fail-closed fact reduction (old `query/facts.rs` lines 167 to 769): the calendar facts one
//! EVENT's claims carry, as one read lane sees them. Pure: the spine reads the claims through the view it is
//! handed, decodes each into a [`CalendarClaimValue`] and passes them here; this module reads no row.

use crate::claim_values::{
    CalendarAttendeeValue, CalendarBusyTransparency, CalendarOrigin, CalendarSeriesExceptionValue, CalendarSeriesMasterValue, CalendarStatus,
    CalendarTimeKind, CalendarTimeKindValue, CalendarWallTimeValue,
};
use crate::series::TimeRange;
use core_pack_api::rows::memory::{ClaimId, EntityId};

/// Which single fact of an EVENT a claim decides, read from its kind (old: its predicate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFactKind {
    Origin,
    TimeKind,
    WallTime,
    Tz,
    Status,
    Passport,
    SeriesMaster,
    SeriesException,
    /// Another `calendar.*` claim (attendee, rrule, meeting link, successor): it makes the EVENT a calendar
    /// EVENT and decides no fact here.
    Other,
}

/// A `calendar.*` claim's value as the spine decoded it (old: an `rmpv` value read by `claims/codec.rs`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarClaimValue {
    Origin(CalendarOrigin),
    TimeKind(CalendarTimeKindValue),
    /// The civil start and, for a floating or all-day EVENT, its exclusive civil end.
    WallTime(CalendarWallTimeValue, Option<CalendarWallTimeValue>),
    Tz(String),
    Status(CalendarStatus),
    /// A passport's system and UID, and whether its source still reports the UID (`presence` live).
    Passport { system: String, uid: String, live: bool },
    SeriesMaster(CalendarSeriesMasterValue),
    SeriesException(CalendarSeriesExceptionValue),
    /// The source's recurrence text, word for word (`calendar.rrule`).
    Rrule(String),
    Attendee(CalendarAttendeeValue),
    MeetingLink(String),
    /// Another `calendar.*` claim (successor, a passport's other fields): it makes the EVENT a calendar EVENT and
    /// decides no fact here.
    Other,
}

/// One `calendar.*` claim on an EVENT as a read lane projects it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedClaim {
    pub id: ClaimId,
    /// The value this lane admits, decoded.
    pub value: Option<CalendarClaimValue>,
    /// The fact a live claim decides that this lane may not read.
    pub withheld: Option<CalendarFactKind>,
    /// The admitted value awaits its owner's confirmation.
    pub held: bool,
}

/// What an operational read takes from a claim awaiting its owner's
/// critical confirm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Main's read: the claim counts as written.
    Raw,
    /// An action takes nothing from it.
    Settled,
    /// Free/busy: it keeps its EVENT a calendar member and its time busy,
    /// and none of its values frees time.
    Busy,
}

/// A claim the actor's lane read in `txn`: its admitted body, else the

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneFact<T> {
    /// No live claim carries this fact, or free/busy pins a held one to the
    /// default.
    Absent,
    /// This lane read the deciding claim.
    Read(T),
    /// A live claim decides this fact and this lane may not read it.
    Withheld,
}

/// A `calendar.wall_time` value: its civil start and, for a floating or
/// all-day EVENT, its exclusive civil end.
pub type WallTimeFact = (CalendarWallTimeValue, Option<CalendarWallTimeValue>);

/// The most a civil time runs ahead of UTC in any zone (UTC+14).
const EASTERNMOST_OFFSET_SECS: u64 = 14 * 3_600;

/// The most a civil time runs behind UTC in any zone (UTC−12).
const WESTERNMOST_OFFSET_SECS: u64 = 12 * 3_600;

/// A civil time's seconds on the UTC clock, or `None` for a leap second or a
/// time before the epoch.
fn civil_seconds(wall: CalendarWallTimeValue) -> Option<u64> {
    let at = chrono::NaiveDate::from_ymd_opt(wall.y, u32::from(wall.mo), u32::from(wall.d))?
        .and_hms_opt(u32::from(wall.h), u32::from(wall.mi), u32::from(wall.s))?;
    u64::try_from(at.and_utc().timestamp()).ok()
}

/// Where an occurrence of a civil series starting at `start` (a key on the
/// UTC carrier) can fall, `length` seconds of civil time long: from its start
/// where that comes first to its end where that comes last, as
/// [`CalendarEventFacts::wall_span`] spans a lone civil EVENT (FIX 16568).
pub fn civil_envelope(start: u64, length: u64) -> TimeRange {
    TimeRange {
        start: start.saturating_sub(EASTERNMOST_OFFSET_SECS),
        end: start
            .saturating_add(length)
            .saturating_add(WESTERNMOST_OFFSET_SECS),
    }
}

/// How far a civil occurrence's span reaches before and after its start key.
pub const CIVIL_REACH_SECS: (u64, u64) =
    (EASTERNMOST_OFFSET_SECS, WESTERNMOST_OFFSET_SECS);

/// How a floating or all-day EVENT's civil time lands on the UTC clock
/// (fix list row 17868), read once per EVENT and applied to each of its
/// occurrences.
pub enum CivilProjector {
    /// An all-day EVENT in a zone this engine resolves: each of its days
    /// runs from its own midnight in that zone to the next.
    Zoned(crate::tz::ResolvedTimeZone),
    /// A floating EVENT, or an all-day one in no zone or in one this engine
    /// does not resolve: wherever its civil time falls in some zone.
    Envelope,
    /// An all-day EVENT whose deciding zone this lane may not read: it
    /// spans nothing here, never the wider envelope.
    Withheld,
}

impl CivilProjector {
    /// The inclusive UTC span of a civil occurrence starting at `start` (a
    /// key on the UTC carrier) and `length` seconds of civil time long, as
    /// [`CalendarEventFacts::civil_extent`] measures it: its last second, so
    /// its exclusive end is one second later. Each bound is read in the zone
    /// on its own day, so a day a clock change shortens or lengthens spans
    /// its true hours. `None` when it spans nothing this lane may place, or
    /// a day the zone skips whole.
    pub fn span(&self, start: u64, length: u64) -> Option<TimeRange> {
        match self {
            Self::Envelope => Some(civil_envelope(start, length)),
            Self::Withheld => None,
            Self::Zoned(zone) => {
                let first = zone.carrier_to_utc(start)?;
                let end = zone.carrier_to_utc(start.checked_add(length)?.checked_add(1)?)?;
                (end > first).then(|| TimeRange {
                    start: first,
                    end: end - 1,
                })
            }
        }
    }
}

/// The calendar facts one EVENT's admitted claims carry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventFacts {
    origin: LaneFact<CalendarOrigin>,
    time_kind: LaneFact<CalendarTimeKindValue>,
    wall_time: LaneFact<WallTimeFact>,
    /// The `calendar.tz` zone, which places an all-day EVENT's days.
    zone: LaneFact<String>,
    /// Under the busy hold, the deciding kind is a held floating or all-day
    /// one, this one: the row keeps its header's interval and every zone's
    /// reach of its wall time too (fix list row 17868).
    held_civil: Option<CalendarTimeKind>,
    status: LaneFact<CalendarStatus>,
    systems: Vec<String>,
    uids: Vec<String>,
    series: Option<CalendarSeriesMasterValue>,
    exception: Option<CalendarSeriesExceptionValue>,
    series_withheld: bool,
    exception_withheld: bool,
}

impl CalendarEventFacts {
    pub fn series(
        &self,
    ) -> Option<&CalendarSeriesMasterValue> {
        self.series.as_ref()
    }
    pub fn exception(
        &self,
    ) -> Option<&CalendarSeriesExceptionValue> {
        self.exception.as_ref()
    }
    pub fn uids(&self) -> &[String] {
        &self.uids
    }
    pub fn series_withheld(&self) -> bool {
        self.series_withheld
    }
    pub fn exception_withheld(&self) -> bool {
        self.exception_withheld
    }
    fn utc_anchored(&self) -> bool {
        match self.time_kind {
            LaneFact::Read(kind) => matches!(
                kind.kind,
                CalendarTimeKind::Absolute
                    | CalendarTimeKind::Zoned
            ),
            LaneFact::Absent => true,
            LaneFact::Withheld => false,
        }
    }

    /// Where a floating or all-day EVENT can fall (FIX 7844). Such an EVENT
    /// names civil time and no instant. An all-day EVENT in a zone this
    /// engine resolves covers its days in that zone, each from its own
    /// midnight to the next (fix list row 17868). Otherwise it covers every
    /// instant its civil start and exclusive end span in some zone: from its
    /// start where that comes first (UTC+14) to its end where that comes
    /// last (UTC−12). A window that meets its day finds it, and free/busy
    /// keeps all of it busy. An EVENT with no stored end covers its start
    /// alone. `None` for an anchored EVENT, or one whose wall time or zone
    /// this lane cannot read.
    fn wall_span(&self) -> Option<TimeRange> {
        let (start, length) = self.placed_extent()?;
        self.civil_projector().span(start, length)
    }

    /// The civil start and civil length this row places: a floating or
    /// all-day EVENT's ([`Self::civil_extent`]), or under the busy hold a
    /// held floating or all-day kind's, which [`Self::civil_projector`]
    /// spans across every zone's reach beside the header's interval (fix
    /// list row 17868).
    pub fn placed_extent(&self) -> Option<(u64, u64)> {
        match self.civil_extent() {
            Some(extent) => Some(extent),
            None if self.held_civil.is_some() => self.wall_extent(),
            None => None,
        }
    }

    /// How this EVENT's civil time lands on the UTC clock: its days in its
    /// `calendar.tz` zone for an all-day EVENT in a zone this engine
    /// resolves (fix list row 17868), else the all-zone envelope. A zone the
    /// lane may not read places nothing.
    pub fn civil_projector(&self) -> CivilProjector {
        // A held all-day kind keeps every zone's reach, unless its zone is
        // one this lane may not read: then, as the written row, it places
        // nothing.
        if self.held_civil == Some(CalendarTimeKind::AllDay)
            && matches!(self.zone, LaneFact::Withheld)
        {
            return CivilProjector::Withheld;
        }
        if !self.civil_all_day() {
            return CivilProjector::Envelope;
        }
        match &self.zone {
            LaneFact::Read(name) => crate::tz::ResolvedTimeZone::new(name)
                .map_or(CivilProjector::Envelope, CivilProjector::Zoned),
            LaneFact::Absent => CivilProjector::Envelope,
            LaneFact::Withheld => CivilProjector::Withheld,
        }
    }

    /// The civil start (a key on the UTC carrier) and civil length of a
    /// floating or all-day EVENT, read from its admitted wall time as
    /// [`Self::wall_span`] reads it, before any zone's reach widens it: the
    /// first occurrence of a civil series (FIX 16568).
    pub fn civil_extent(&self) -> Option<(u64, u64)> {
        let LaneFact::Read(kind) = self.time_kind else {
            return None;
        };
        if !matches!(
            kind.kind,
            CalendarTimeKind::Floating
                | CalendarTimeKind::AllDay
        ) {
            return None;
        }
        self.wall_extent()
    }

    /// The civil start and civil length the admitted wall time reads, as
    /// [`Self::civil_extent`] reads it, whatever the kind.
    fn wall_extent(&self) -> Option<(u64, u64)> {
        let LaneFact::Read((start, end)) = self.wall_time else {
            return None;
        };
        let start = civil_seconds(start)?;
        let last = match end {
            Some(end) => civil_seconds(end)?.saturating_sub(1).max(start),
            None => start,
        };
        Some((start, last - start))
    }

    /// The civil time from a floating or all-day EVENT's start to its
    /// exclusive end, `None` when it names no end (FIX 17869).
    pub fn civil_duration(&self) -> Option<u64> {
        let LaneFact::Read((start, Some(end))) = self.wall_time else {
            return None;
        };
        Some(civil_seconds(end)?.saturating_sub(civil_seconds(start)?))
    }

    /// Whether this EVENT is all-day (dates), as its admitted time kind
    /// reads; a floating one names wall times (FIX 17869).
    pub fn civil_all_day(&self) -> bool {
        matches!(
            self.time_kind,
            LaneFact::Read(kind) if kind.kind == CalendarTimeKind::AllDay
        )
    }

    pub fn origin(&self) -> Option<CalendarOrigin> {
        match self.origin {
            LaneFact::Absent => Some(CalendarOrigin::Dreamer),
            LaneFact::Read(origin) => Some(origin),
            LaneFact::Withheld => None,
        }
    }

    /// Whether this EVENT consumes availability.
    ///
    /// CAL-00 mints `busy_transparency` on `calendar.time_kind` with `busy` as
    /// the default, so an EVENT that carries the family but no time-kind claim
    /// still blocks: only an explicit `free` transparency opts out. That
    /// default is scoped to a *genuinely absent* claim — a claim this lane may
    /// not read defaults the other way, or the actor's union would gain an
    /// interval the internal one omits.
    pub fn blocks_time(&self) -> bool {
        match self.time_kind {
            LaneFact::Read(kind) => kind.busy_transparency == CalendarBusyTransparency::Busy,
            LaneFact::Absent => true,
            LaneFact::Withheld => false,
        }
    }

    /// Whether this EVENT must be treated as cancelled.
    ///
    /// A1's multi-source law never deletes a cancelled EVENT, so cancellation
    /// is only representable as this claim. Freebusy therefore has to read it:
    /// leaving a cancelled EVENT in the union would force BK-00 to re-filter,
    /// which is exactly what the busy-only projection law forbids. A withheld
    /// `calendar.status` reads as cancelled for the same reason `blocks_time`
    /// fails closed — the lane cannot rule a cancellation out.
    pub fn is_cancelled(&self) -> bool {
        match self.status {
            LaneFact::Read(status) => status == CalendarStatus::Cancelled,
            LaneFact::Absent => false,
            LaneFact::Withheld => true,
        }
    }

    pub fn systems(&self) -> &[String] {
        &self.systems
    }
}

/// One EVENT row the calendar surface admits.


/// One EVENT row the calendar surface admits (old `query/facts.rs` lines 538 to 560 and `event_row_of`, 874 to
/// 893). The name and the claim ids the old row carried are read by the spine beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventRow {
    pub id: EntityId,
    /// Inclusive UTC occurrence, or `None` for an EVENT that stores none.
    ///
    /// The anchored/unanchored distinction rides all the way to the consumers
    /// on purpose: flattened to a bare [`TimeRange`], an undated EVENT reads as
    /// the interval `[0, 0]` and starts occupying Unix second zero in both
    /// range search and the busy union.
    pub occurred: Option<TimeRange>,
    /// Inclusive UTC span a floating or all-day EVENT covers: an all-day
    /// one's days in its zone, else wherever it falls in some zone
    /// (`CalendarEventFacts::wall_span`), which range search and free/busy
    /// read where `occurred` is `None`; `None` for an anchored EVENT.
    pub wall_span: Option<TimeRange>,
    pub facts: CalendarEventFacts,
}

impl CalendarEventRow {
    /// The row of EVENT `id` whose stored time span is `stored` (start and end in UTC seconds; `(0, 0)` is none,
    /// and a reversed pair is read in order, as the old `occurred_range`), with its reduced `facts`.
    #[must_use]
    pub fn new(id: EntityId, stored: (u64, u64), facts: CalendarEventFacts) -> Self {
        let occurred = (facts.utc_anchored() && stored != (0, 0))
            .then(|| TimeRange { start: stored.0.min(stored.1), end: stored.0.max(stored.1) });
        Self { id, occurred, wall_span: facts.wall_span(), facts }
    }
}

/// Collects the calendar facts an EVENT's admitted claims carry.
///
/// Returns `None` when the entity carries no admitted `calendar.*` claim at
/// all: family membership is CAL-00's exact table, never a `calendar.` prefix
/// match, so an ordinary EVENT is not silently treated as a calendar EVENT.
/// (Ported: the caller hands only `calendar.*` claims, decoded; the table is the kinds the pack declares.)
#[must_use]
pub fn reduce_event_facts(projected: &[ProjectedClaim], hold: Hold) -> Option<CalendarEventFacts> {
    let mut family_member = false;
    let mut origin: Option<(ClaimId, LaneFact<CalendarOrigin>)> = None;
    let mut time_kind: Option<(ClaimId, LaneFact<CalendarTimeKindValue>)> = None;
    let mut wall_time: Option<(ClaimId, LaneFact<WallTimeFact>)> = None;
    let mut zone: Option<(ClaimId, LaneFact<String>)> = None;
    let mut held_civil_kinds: Vec<(ClaimId, CalendarTimeKind)> = Vec::new();
    let mut status: Option<(ClaimId, LaneFact<CalendarStatus>)> = None;
    let mut systems = Vec::new();
    let mut uids = Vec::new();
    let mut series = None;
    let mut exception = None;
    let mut series_withheld = false;
    let mut exception_withheld = false;

    for claim in projected {
        let claim_id = claim.id;
        let Some(value) = &claim.value else {
            // A claim this lane hides still decides the projection when it is
            // one of the two single-cardinality facts, so it enters the same
            // lowest-id contest as an admitted one — as `Withheld`, never as a
            // value. Family membership is deliberately NOT set from a withheld
            // claim: an actor who can read no calendar claim on this EVENT
            // sees no calendar EVENT.
            match claim.withheld {
                Some(CalendarFactKind::Origin) => replace_when_lower(&mut origin, claim_id, LaneFact::Withheld),
                Some(CalendarFactKind::TimeKind) => replace_when_lower(&mut time_kind, claim_id, LaneFact::Withheld),
                Some(CalendarFactKind::WallTime) => replace_when_lower(&mut wall_time, claim_id, LaneFact::Withheld),
                Some(CalendarFactKind::Tz) => replace_when_lower(&mut zone, claim_id, LaneFact::Withheld),
                Some(CalendarFactKind::Status) => replace_when_lower(&mut status, claim_id, LaneFact::Withheld),
                Some(CalendarFactKind::SeriesMaster) => series_withheld = true,
                Some(CalendarFactKind::SeriesException) => exception_withheld = true,
                _ => {}
            }
            continue;
        };
        // The hold falls on the branch that enables: an action takes no row
        // from a held claim, and free/busy takes its occupancy (membership,
        // CAL-00's busy defaults, a passport's system) but no value that
        // frees time.
        if claim.held && hold != Hold::Raw {
            if hold == Hold::Busy {
                family_member = true;
                match value {
                    // A held kind reads as CAL-00's busy default, anchored
                    // on the header. A held floating or all-day kind also
                    // places its civil time across every zone's reach, so
                    // with its zone held too the EVENT never narrows to the
                    // written zone's days (fix list row 17868).
                    CalendarClaimValue::TimeKind(value) => {
                        if matches!(value.kind, CalendarTimeKind::Floating | CalendarTimeKind::AllDay) {
                            held_civil_kinds.push((claim_id, value.kind));
                        }
                        replace_when_lower(&mut time_kind, claim_id, LaneFact::Absent);
                    }
                    // A wall time only places occupancy; it frees nothing.
                    CalendarClaimValue::WallTime(start, end) => {
                        replace_when_lower(&mut wall_time, claim_id, LaneFact::Read((*start, *end)));
                    }
                    // A zone narrows an all-day day from every zone's reach
                    // to its own, freeing the rest: held, the day keeps the
                    // envelope.
                    CalendarClaimValue::Tz(_) => replace_when_lower(&mut zone, claim_id, LaneFact::Absent),
                    CalendarClaimValue::Status(_) => replace_when_lower(&mut status, claim_id, LaneFact::Absent),
                    CalendarClaimValue::Passport { system, live: true, .. } => systems.push(system.clone()),
                    _ => {}
                }
            }
            continue;
        }
        family_member = true;
        match value {
            CalendarClaimValue::Origin(value) => replace_when_lower(&mut origin, claim_id, LaneFact::Read(*value)),
            CalendarClaimValue::TimeKind(value) => replace_when_lower(&mut time_kind, claim_id, LaneFact::Read(*value)),
            CalendarClaimValue::WallTime(start, end) => {
                replace_when_lower(&mut wall_time, claim_id, LaneFact::Read((*start, *end)));
            }
            CalendarClaimValue::Tz(value) => replace_when_lower(&mut zone, claim_id, LaneFact::Read(value.clone())),
            CalendarClaimValue::Status(value) => replace_when_lower(&mut status, claim_id, LaneFact::Read(*value)),
            CalendarClaimValue::Passport { system, uid, live: true } => {
                systems.push(system.clone());
                uids.push(uid.clone());
            }
            CalendarClaimValue::SeriesMaster(value) if series.is_none() => series = Some(value.clone()),
            CalendarClaimValue::SeriesException(value) if exception.is_none() => exception = Some(value.clone()),
            _ => {}
        }
    }

    if !family_member {
        return None;
    }
    systems.sort_unstable();
    systems.dedup();
    // Two calendars may carry one UID for the same EVENT; it is one series
    // either way, and each (UID, original start) is one occurrence (FIX 9653).
    uids.sort_unstable();
    uids.dedup();
    let held_civil = time_kind
        .as_ref()
        .and_then(|(id, _)| held_civil_kinds.iter().find(|(held, _)| held == id).map(|&(_, kind)| kind));
    Some(CalendarEventFacts {
        held_civil,
        origin: origin.map_or(LaneFact::Absent, |(_, fact)| fact),
        time_kind: time_kind.map_or(LaneFact::Absent, |(_, fact)| fact),
        wall_time: wall_time.map_or(LaneFact::Absent, |(_, fact)| fact),
        zone: zone.map_or(LaneFact::Absent, |(_, fact)| fact),
        status: status.map_or(LaneFact::Absent, |(_, fact)| fact),
        systems,
        uids,
        series,
        exception,
        series_withheld,
        exception_withheld,
    })
}

/// Keeps the lowest-id claim for a single-cardinality predicate.
///
/// Supersession already guarantees one live claim per `(subject, predicate)`;
/// a second live row is a data defect, and picking the lowest id makes the
/// projection deterministic instead of iteration-order dependent — the same
/// tie-break rule `freebusy`'s merged-interval representative uses.
fn replace_when_lower<T>(slot: &mut Option<(ClaimId, T)>, id: ClaimId, value: T) {
    match slot {
        Some((current, _)) if *current <= id => {}
        _ => *slot = Some((id, value)),
    }
}
