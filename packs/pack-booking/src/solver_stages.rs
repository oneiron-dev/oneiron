// PORTED FROM crates/oneiron/src/booking/solver/stages.rs @ fc850abbb26
//! The solver's eight stages, in their order (the order is law):
//! 1 working hours, 2 busy time, 3 buffers, 4 notice and horizon, 5 the step grid and the visitor-local caps,
//! 6 live holds, 7 routing, 8 the visitor's constraint, the rank and the result.
//!
//! Every stage is a function of its arguments. The old stages compared every range with every blocker, hold, bucket
//! and binding; here each such pairing is one sweep or one search over a sorted list.

use std::collections::{BTreeMap, BTreeSet};

use crate::civil_time::{
    ZoneRules, civil_date_text, host_zone_refusal, local_day, local_weekday_minute, wall_window_to_utc, week_of,
    weekday_of,
};
use crate::constraint::Constraint;
use crate::event_type::{EventType, RoutingMode, WeeklyWallWindow};
use crate::refusal::BookingRefusal;
use crate::solver::{BookingCapKind, BookingCounts, FullDay, RankedSlot, SlotHostBinding, SolveResult};
use crate::span::{Span, intersect, normalize, overlaps_any, subtract};

/// The rank of a slot inside a host's preferred hours.
pub const PREFERRED_RANK: f32 = 1.0;
/// The rank of a slot that is merely bookable.
pub const ORDINARY_RANK: f32 = 0.5;
const SECS_PER_MINUTE: u64 = 60;

/// Per host, its spans.
pub type HostSpans = Vec<(String, Vec<Span>)>;
/// Per host, its mask and its busy time.
pub type HostSpansWithBusy = Vec<(String, Vec<Span>, Vec<Span>)>;
/// Visitor-local days a cap emptied, each with the cap that did (the daily cap when both are reached).
pub type CapFilledDays = BTreeMap<i64, BookingCapKind>;

/// Minute windows of one day, merged, for a search instead of a scan.
#[derive(Debug, Clone, Default)]
pub struct MinuteWindows(Vec<(u16, u16)>);

impl MinuteWindows {
    fn of(windows: impl Iterator<Item = (u16, u16)>) -> Self {
        let mut sorted: Vec<(u16, u16)> = windows.filter(|(start, end)| start < end).collect();
        sorted.sort_unstable();
        let mut merged: Vec<(u16, u16)> = Vec::with_capacity(sorted.len());
        for (start, end) in sorted {
            match merged.last_mut() {
                Some(open) if start <= open.1 => open.1 = open.1.max(end),
                _ => merged.push((start, end)),
            }
        }
        Self(merged)
    }

    fn contains(&self, minute: u16) -> bool {
        let after = self.0.partition_point(|window| window.1 <= minute);
        self.0.get(after).is_some_and(|window| window.0 <= minute)
    }

    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn by_weekday(windows: &[WeeklyWallWindow]) -> [MinuteWindows; 7] {
    std::array::from_fn(|weekday| {
        MinuteWindows::of(
            windows
                .iter()
                .filter(|window| usize::from(window.weekday) == weekday)
                .map(|window| (window.start_minute, window.end_minute)),
        )
    })
}

// Stage 1: working hours.

/// Each host's weekly wall windows as UTC spans inside `requested`. An occurrence whose boundary falls in a
/// spring-forward gap is skipped, never shifted or widened.
///
/// # Errors
/// `InvalidConfig` for a host zone the tables cannot resolve.
pub fn working_hours_mask(event_type: &EventType, requested: Span, zones: &dyn ZoneRules) -> Result<HostSpans, BookingRefusal> {
    let mut per_host = Vec::with_capacity(event_type.hosts.len());
    for host in &event_type.hosts {
        let mut spans = Vec::new();
        if requested.start < requested.end {
            let mut on_weekday: [Vec<&WeeklyWallWindow>; 7] = Default::default();
            for window in &host.working_hours {
                if let Some(list) = on_weekday.get_mut(usize::from(window.weekday)) {
                    list.push(window);
                }
            }
            let first = local_day(zones, requested.start, &host.host_tz).map_err(|fault| host_zone_refusal(&fault))?;
            let last = local_day(zones, requested.end - 1, &host.host_tz).map_err(|fault| host_zone_refusal(&fault))?;
            for day in first..=last {
                for window in &on_weekday[usize::from(weekday_of(day))] {
                    if let Some(span) = wall_window_to_utc(zones, day, window.start_minute, window.end_minute, &host.host_tz)?
                        && let Some(clipped) = intersect(span, requested)
                    {
                        spans.push(clipped);
                    }
                }
            }
            normalize(&mut spans);
        }
        per_host.push((host.host_ref.clone(), spans));
    }
    Ok(per_host)
}

// Stage 2: busy time.

/// Joins each host's busy time (from `calendar.busy`, already busy-only and half-open) to its mask.
///
/// # Errors
/// `InvalidConfig` when a host has no busy read: an absent read is a wiring fault, never an empty one.
pub fn attach_busy(host_masks: HostSpans, busy_by_host: &[(String, Vec<Span>)]) -> Result<HostSpansWithBusy, BookingRefusal> {
    let busy: BTreeMap<&str, &Vec<Span>> = busy_by_host.iter().rev().map(|(host, spans)| (host.as_str(), spans)).collect();
    host_masks
        .into_iter()
        .map(|(host, mask)| {
            let spans = busy
                .get(host.as_str())
                .map(|spans| (*spans).clone())
                .ok_or_else(|| BookingRefusal::InvalidConfig(format!("host {host} has no freebusy projection")))?;
            Ok((host, mask, spans))
        })
        .collect()
}

// Stage 3: buffers.

/// The free time needed either side of a busy span: one meeting's post buffer and the other's pre buffer. Also how
/// far outside the extent a busy span still reaches, so the busy read is padded by it.
#[must_use]
pub fn buffer_pad(event_type: &EventType) -> u64 {
    (u64::from(event_type.pre_buffer_min) + u64::from(event_type.post_buffer_min)).saturating_mul(SECS_PER_MINUTE)
}

/// Removes busy time grown by the pad on both sides; the candidate itself keeps its booked length.
#[must_use]
pub fn apply_buffers(host_inputs: HostSpansWithBusy, event_type: &EventType) -> HostSpans {
    let pad = buffer_pad(event_type);
    host_inputs
        .into_iter()
        .map(|(host, mask, busy)| {
            let blockers = busy
                .iter()
                .map(|span| Span { start: span.start.saturating_sub(pad), end: span.end.saturating_add(pad) })
                .collect();
            (host, subtract(mask, blockers))
        })
        .collect()
}

// Stage 4: notice and horizon.

/// What `requested` leaves of `[now + notice, now + horizon]`; `None`: nothing is bookable and nothing need be read.
/// Applied once more before the reads, so the reads stay within the page's own horizon.
#[must_use]
pub fn bookable_extent(requested: Span, now_utc: u64, event_type: &EventType) -> Option<Span> {
    intersect(
        requested,
        Span {
            start: now_utc.saturating_add(event_type.min_notice_secs),
            end: now_utc.saturating_add(event_type.booking_window_secs),
        },
    )
}

/// Clips every mask to the bookable extent.
#[must_use]
pub fn enforce_notice_and_window(host_masks: HostSpans, now_utc: u64, requested: Span, event_type: &EventType) -> HostSpans {
    let bounds = bookable_extent(requested, now_utc, event_type);
    host_masks
        .into_iter()
        .map(|(host, mask)| {
            let clipped = bounds
                .map(|bounds| mask.into_iter().filter_map(|span| intersect(span, bounds)).collect())
                .unwrap_or_default();
            (host, clipped)
        })
        .collect()
}

// Stage 5: the step grid and the caps.

/// The confirmed counts as tallies by visitor-local day and week, made once per solve.
pub struct CapTallies {
    daily: BTreeMap<i64, u32>,
    weekly: BTreeMap<i64, u32>,
}

impl CapTallies {
    /// A bucket is charged to the visitor-local day its start falls on; one with no local day charges nothing.
    #[must_use]
    pub fn of(counts: &BookingCounts, visitor_tz: &str, zones: &dyn ZoneRules) -> Self {
        let mut daily = BTreeMap::new();
        for bucket in &counts.daily {
            if let Ok(day) = local_day(zones, bucket.window_start_utc, visitor_tz) {
                let tally: &mut u32 = daily.entry(day).or_default();
                *tally = tally.saturating_add(u32::from(bucket.confirmed));
            }
        }
        let mut weekly = BTreeMap::new();
        for bucket in &counts.weekly {
            if let Ok(day) = local_day(zones, bucket.window_start_utc, visitor_tz) {
                let tally: &mut u32 = weekly.entry(week_of(day)).or_default();
                *tally = tally.saturating_add(u32::from(bucket.confirmed));
            }
        }
        Self { daily, weekly }
    }
}

/// Cuts candidates on a step grid anchored at the epoch (so two hosts share instants and `Both` can meet) and
/// drops those over a visitor-local cap.
#[must_use]
pub fn apply_event_type_knobs(
    host_masks: HostSpans,
    event_type: &EventType,
    visitor_tz: &str,
    tallies: &CapTallies,
    filled: &mut CapFilledDays,
    zones: &dyn ZoneRules,
) -> HostSpans {
    let duration = u64::from(event_type.duration_min).saturating_mul(SECS_PER_MINUTE);
    let step = u64::from(event_type.slot_step_min).saturating_mul(SECS_PER_MINUTE);
    host_masks
        .into_iter()
        .map(|(host, mask)| {
            let mut slots = Vec::new();
            for span in mask {
                let mut start = span.start.div_ceil(step).saturating_mul(step);
                while let Some(end) = start.checked_add(duration) {
                    if end > span.end {
                        break;
                    }
                    slots.push(Span { start, end });
                    let Some(next) = start.checked_add(step) else { break };
                    start = next;
                }
            }
            (host, retain_under_caps(slots, event_type, visitor_tz, tallies, filled, zones))
        })
        .collect()
}

/// Drops candidates whose visitor-local day or week is at its cap, and records each such day. A candidate with no
/// visitor-local day cannot be charged, so it is not offered.
fn retain_under_caps(
    slots: Vec<Span>,
    event_type: &EventType,
    visitor_tz: &str,
    tallies: &CapTallies,
    filled: &mut CapFilledDays,
    zones: &dyn ZoneRules,
) -> Vec<Span> {
    if event_type.daily_cap.is_none() && event_type.weekly_cap.is_none() {
        return slots;
    }
    let under = |cap: Option<u16>, tally: Option<&u32>| cap.is_none_or(|cap| tally.copied().unwrap_or(0) < u32::from(cap));
    slots
        .into_iter()
        .filter(|slot| {
            let Ok(day) = local_day(zones, slot.start, visitor_tz) else {
                return false;
            };
            let cap = if !under(event_type.daily_cap, tallies.daily.get(&day)) {
                BookingCapKind::Daily
            } else if !under(event_type.weekly_cap, tallies.weekly.get(&week_of(day))) {
                BookingCapKind::Weekly
            } else {
                return true;
            };
            filled.entry(day).or_insert(cap);
            false
        })
        .collect()
}

// Stage 6: live holds.

/// Removes every candidate a live hold overlaps. A hold reserves the meeting, so it blocks every host. As in the
/// old rule, an empty hold `[t, t)` strictly inside a candidate also takes it.
#[must_use]
pub fn subtract_live_holds(host_masks: HostSpans, holds: &[Span]) -> HostSpans {
    let mut sorted = holds.to_vec();
    normalize(&mut sorted);
    let mut instants: Vec<u64> = holds.iter().filter(|hold| hold.start >= hold.end).map(|hold| hold.start).collect();
    instants.sort_unstable();
    let held = |slot: Span| {
        let first_after_start = instants.partition_point(|instant| *instant <= slot.start);
        overlaps_any(&sorted, slot) || instants.get(first_after_start).is_some_and(|instant| *instant < slot.end)
    };
    host_masks.into_iter().map(|(host, slots)| (host, slots.into_iter().filter(|slot| !held(*slot)).collect())).collect()
}

// Stage 7: routing.

/// `Either` keeps the lowest host ref offering the whole slot; `Both` keeps a slot only when every host offers it.
/// The order of the input does not matter.
#[must_use]
pub fn route_host_masks(host_masks: HostSpans, mode: RoutingMode) -> Vec<SlotHostBinding> {
    let host_count = host_masks.len();
    let mut routed = BTreeMap::<(u64, u64), Vec<String>>::new();
    for (host, slots) in host_masks {
        for slot in slots {
            routed.entry((slot.start, slot.end)).or_default().push(host.clone());
        }
    }
    routed
        .into_iter()
        .filter_map(|((start_utc, end_utc), mut host_refs)| {
            host_refs.sort();
            host_refs.dedup();
            match mode {
                RoutingMode::Either => host_refs.truncate(1),
                RoutingMode::Both if host_refs.len() != host_count => return None,
                RoutingMode::Both => {}
            }
            Some(SlotHostBinding { start_utc, end_utc, host_refs, host_zones: Vec::new() })
        })
        .collect()
}

// Stage 8: the constraint, the rank, the result.

/// The visitor's constraint, made searchable once per solve.
struct ConstraintTest<'a> {
    constraint: &'a Constraint,
    local_windows: MinuteWindows,
}

impl ConstraintTest<'_> {
    fn admits(&self, slot: Span, visitor_tz: &str, zones: &dyn ZoneRules) -> bool {
        if let Some(window) = self.constraint.utc_window {
            // The constraint's window is inclusive.
            let Some(end) = window.end.checked_add(1) else { return false };
            if slot.start < window.start || slot.end > end {
                return false;
            }
        }
        let Ok((weekday, minute)) = local_weekday_minute(zones, slot.start, visitor_tz) else {
            return false;
        };
        if !self.constraint.weekdays.is_empty() && !self.constraint.weekdays.iter().any(|day| day.index() == weekday) {
            return false;
        }
        self.local_windows.is_empty() || self.local_windows.contains(minute)
    }
}

/// Applies the constraint, the caps once more (this is the one stage that sees the final offered set, whatever
/// routing ran), ranks and emits. Order: rank descending by `total_cmp`, then start, then end; a rank that is not
/// finite never leaves. A binding whose hosts' zones are not all on the row is not emitted.
#[must_use]
pub fn rank_and_emit(
    slots: Vec<SlotHostBinding>,
    event_type: &EventType,
    constraint: Option<&Constraint>,
    visitor_tz: &str,
    tallies: &CapTallies,
    mut filled: CapFilledDays,
    zones: &dyn ZoneRules,
) -> SolveResult {
    let test = constraint.map(|constraint| ConstraintTest {
        constraint,
        local_windows: MinuteWindows::of(constraint.local_time_windows.iter().map(|window| (window.start_minute, window.end_minute))),
    });
    let admitted: Vec<Span> = slots
        .iter()
        .map(|slot| Span { start: slot.start_utc, end: slot.end_utc })
        .filter(|slot| test.as_ref().is_none_or(|test| test.admits(*slot, visitor_tz, zones)))
        .collect();
    let preferred: Vec<(&str, [MinuteWindows; 7])> =
        event_type.hosts.iter().map(|host| (host.host_tz.as_str(), by_weekday(&host.preferred_hours))).collect();
    let mut ranked: Vec<RankedSlot> = retain_under_caps(admitted, event_type, visitor_tz, tallies, &mut filled, zones)
        .into_iter()
        .map(|slot| RankedSlot { start_utc: slot.start, end_utc: slot.end, rank: rank_of(slot, &preferred, zones) })
        .filter(|slot| slot.rank.is_finite())
        .collect();
    ranked.sort_by(|left, right| {
        right.rank.total_cmp(&left.rank).then(left.start_utc.cmp(&right.start_utc)).then(left.end_utc.cmp(&right.end_utc))
    });
    let offered: BTreeSet<(u64, u64)> = ranked.iter().map(|slot| (slot.start_utc, slot.end_utc)).collect();
    let zone_of: BTreeMap<&str, &str> =
        event_type.hosts.iter().rev().map(|host| (host.host_ref.as_str(), host.host_tz.as_str())).collect();
    let host_bindings = slots
        .into_iter()
        .filter(|binding| offered.contains(&(binding.start_utc, binding.end_utc)))
        .filter_map(|mut binding| {
            // Bind the exact host zones routing chose; a missing one is no reason to emit an unzoned offer.
            binding.host_zones = binding
                .host_refs
                .iter()
                .map(|reference| zone_of.get(reference.as_str()).map(|zone| (*zone).to_owned()))
                .collect::<Option<Vec<_>>>()?;
            Some(binding)
        })
        .collect();
    SolveResult {
        slots: ranked,
        flex_used: false,
        host_bindings,
        full_days: filled.into_iter().map(|(day, cap)| FullDay { date: civil_date_text(day), cap }).collect(),
    }
}

/// A slot inside any host's preferred hours, read at its start, outranks one that is merely bookable.
fn rank_of(slot: Span, preferred: &[(&str, [MinuteWindows; 7])], zones: &dyn ZoneRules) -> f32 {
    let is_preferred = preferred.iter().any(|(zone, windows)| {
        local_weekday_minute(zones, slot.start, zone)
            .is_ok_and(|(weekday, minute)| windows[usize::from(weekday)].contains(minute))
    });
    if is_preferred { PREFERRED_RANK } else { ORDINARY_RANK }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minute_windows_answer_as_a_scan_of_the_windows_would() {
        let windows = MinuteWindows::of([(600, 720), (540, 600), (900, 960), (930, 1_000)].into_iter());
        for minute in 0..1_440 {
            let scan = [(600, 720), (540, 600), (900, 960), (930, 1_000)].iter().any(|(start, end)| *start <= minute && minute < *end);
            assert_eq!(windows.contains(minute), scan, "minute {minute}");
        }
    }

    #[test]
    fn either_routing_keeps_the_lowest_host_and_both_needs_every_host() {
        let masks = || vec![
            ("host-b".to_owned(), vec![Span::new(0, 60), Span::new(60, 120)]),
            ("host-a".to_owned(), vec![Span::new(0, 60)]),
        ];
        let either = route_host_masks(masks(), RoutingMode::Either);
        assert_eq!(either.len(), 2);
        assert_eq!(either[0].host_refs, vec!["host-a".to_owned()]);
        assert_eq!(either[1].host_refs, vec!["host-b".to_owned()]);
        let both = route_host_masks(masks(), RoutingMode::Both);
        assert_eq!(both.len(), 1);
        assert_eq!(both[0].host_refs, vec!["host-a".to_owned(), "host-b".to_owned()]);
    }

    proptest::proptest! {
        #[test]
        fn subtracting_holds_by_search_equals_the_old_scan(
            slots in proptest::collection::vec((0u64..200, 1u64..40), 0..12),
            holds in proptest::collection::vec((0u64..200, 0u64..40), 0..12),
        ) {
            let slots: Vec<Span> = slots.into_iter().map(|(start, len)| Span::new(start, start + len)).collect();
            let holds: Vec<Span> = holds.into_iter().map(|(start, len)| Span::new(start, start + len)).collect();
            let scan: Vec<Span> = slots.iter().copied().filter(|slot| !holds.iter().any(|hold| crate::span::overlaps(*slot, *hold))).collect();
            let searched = subtract_live_holds(vec![("host-a".to_owned(), slots)], &holds);
            proptest::prop_assert_eq!(&searched[0].1, &scan);
        }
    }

    #[test]
    fn a_partly_held_slot_is_not_bookable_at_all() {
        let masks = vec![("host-a".to_owned(), vec![Span::new(0, 60), Span::new(60, 120), Span::new(120, 180)])];
        let free = subtract_live_holds(masks, &[Span::new(100, 110)]);
        assert_eq!(free[0].1, vec![Span::new(0, 60), Span::new(120, 180)]);
    }
}
