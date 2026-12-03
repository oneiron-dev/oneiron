// PORTED FROM crates/oneiron/src/booking/config.rs lines 1 to 240 and crates/oneiron-records/src/booking/config.rs @ fc850abbb26
//! The event type: one row holds every term the solver, the confirm check and the deposit rule read.
//!
//! Its storage (a row of the kind `booking.event_type`), its look-up and its schema version are the spine's.

use serde::{Deserialize, Serialize};

use crate::civil_time::{DAYS_PER_WEEK, MINUTES_PER_DAY};
use crate::deposit_terms::DepositTerms;
use crate::refusal::BookingRefusal;

/// The longest booking horizon: 366 days.
pub const MAX_BOOKING_WINDOW_SECS: u64 = 366 * 24 * 3_600;
/// The default length of a new event type, in minutes.
pub const DEFAULT_INTRO_DURATION_MIN: u16 = 30;
/// The default notice of a new event type.
pub const DEFAULT_MIN_NOTICE_SECS: u64 = 24 * 3_600;
/// The default notice of a new high-value event type.
pub const HIGH_VALUE_MIN_NOTICE_SECS: u64 = 48 * 3_600;
/// Today's value of the Setting `booking.event_type.max_lengths`: the lengths a visitor may choose among.
pub const DEFAULT_MAX_LENGTHS: usize = 8;

/// Ceilings in code that keep one solve's work bounded whatever the row holds (no policy: set far above use).
pub const HOSTS_CEILING: usize = 256;
pub const WALL_WINDOWS_CEILING: usize = 4_096;
pub const ALLOWED_LENGTHS_CEILING: usize = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoutingMode {
    /// One host offering the whole slot is enough; the lowest host ref is chosen.
    Either,
    /// Every host must offer the slot.
    Both,
}

/// A weekly window of wall minutes: `0 <= start < end <= 1440` on weekday `0 = Monday ..= 6 = Sunday`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeeklyWallWindow {
    pub weekday: u8,
    pub start_minute: u16,
    pub end_minute: u16,
}

impl WeeklyWallWindow {
    fn defect(&self) -> Option<&'static str> {
        if self.weekday >= DAYS_PER_WEEK {
            return Some("booking.event_type weekday must be 0 (Monday) through 6 (Sunday)");
        }
        if self.start_minute >= self.end_minute || self.end_minute > MINUTES_PER_DAY {
            return Some("booking.event_type wall window must satisfy 0 <= start < end <= 1440");
        }
        None
    }
}

/// One host: whose time, read from which calendars, in which zone, at which hours.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostHours {
    /// The host's key; routing orders hosts by it.
    pub host_ref: String,
    pub calendar_refs: Vec<String>,
    /// An IANA zone name.
    pub host_tz: String,
    pub working_hours: Vec<WeeklyWallWindow>,
    pub preferred_hours: Vec<WeeklyWallWindow>,
}

impl HostHours {
    fn defect(&self) -> Option<&'static str> {
        if self.host_tz.is_empty() {
            return Some("booking.event_type host_tz must name an IANA zone");
        }
        if self.calendar_refs.is_empty() {
            return Some("booking.event_type host must bind at least one calendar");
        }
        if self.working_hours.len() > WALL_WINDOWS_CEILING || self.preferred_hours.len() > WALL_WINDOWS_CEILING {
            return Some("booking.event_type holds more wall windows than the ceiling of 4096");
        }
        self.working_hours.iter().chain(&self.preferred_hours).find_map(WeeklyWallWindow::defect)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventType {
    pub key: String,
    pub duration_min: u16,
    /// The lengths a visitor may choose; empty offers `duration_min` alone.
    #[serde(default)]
    pub allowed_durations_min: Vec<u16>,
    pub slot_step_min: u16,
    pub pre_buffer_min: u16,
    pub post_buffer_min: u16,
    pub min_notice_secs: u64,
    pub booking_window_secs: u64,
    pub daily_cap: Option<u16>,
    pub weekly_cap: Option<u16>,
    pub routing: RoutingMode,
    pub hosts: Vec<HostHours>,
    /// Offer the flex windows beside ordinary hours, not only when ordinary hours offer nothing.
    #[serde(default)]
    pub flex_with_ordinary: bool,
    pub flex_windows: Vec<WeeklyWallWindow>,
    #[serde(default)]
    pub deposit: Option<DepositTerms>,
}

impl EventType {
    /// The first rule the row breaks, in the old order; `max_lengths` is the Setting `booking.event_type.max_lengths`.
    #[must_use]
    pub fn defect(&self, max_lengths: usize) -> Option<&'static str> {
        // A key of any length: only a blank one is refused.
        if self.key.trim().is_empty() {
            return Some("booking.event_type key must be non-blank");
        }
        if self.duration_min == 0 {
            return Some("booking.event_type duration_min must be positive");
        }
        if let Some(defect) = allowed_durations_defect(&self.allowed_durations_min, self.duration_min, max_lengths) {
            return Some(defect);
        }
        if self.slot_step_min == 0 {
            return Some("booking.event_type slot_step_min must be positive");
        }
        if self.booking_window_secs == 0 || self.booking_window_secs > MAX_BOOKING_WINDOW_SECS {
            return Some("booking.event_type booking_window_secs must be 1 second to 366 days");
        }
        if self.hosts.is_empty() {
            return Some("booking.event_type must configure at least one host");
        }
        if self.hosts.len() > HOSTS_CEILING {
            return Some("booking.event_type holds more hosts than the ceiling of 256");
        }
        if self.flex_windows.len() > WALL_WINDOWS_CEILING {
            return Some("booking.event_type holds more wall windows than the ceiling of 4096");
        }
        if let Some(defect) = self
            .hosts
            .iter()
            .find_map(HostHours::defect)
            .or_else(|| self.flex_windows.iter().find_map(WeeklyWallWindow::defect))
        {
            return Some(defect);
        }
        // A flag with no effect would read as a choice the solver honours.
        if self.flex_with_ordinary && self.flex_windows.is_empty() {
            return Some("booking.event_type flex_with_ordinary needs flex windows");
        }
        let mut hosts: Vec<&str> = self.hosts.iter().map(|host| host.host_ref.as_str()).collect();
        hosts.sort_unstable();
        if hosts.windows(2).any(|pair| pair[0] == pair[1]) {
            return Some("booking.event_type host_ref must be unique");
        }
        self.deposit.as_ref().and_then(DepositTerms::defect)
    }

    /// # Errors
    /// `InvalidConfig` with the first rule the row breaks.
    pub fn validate(&self, max_lengths: usize) -> Result<(), BookingRefusal> {
        self.defect(max_lengths).map_or(Ok(()), |reason| Err(BookingRefusal::InvalidConfig(reason.to_owned())))
    }

    /// The length a visitor asked, if this event type offers it; none asked is the default length.
    #[must_use]
    pub fn offered_duration_min(&self, asked: Option<u16>) -> Option<u16> {
        match asked {
            None => Some(self.duration_min),
            Some(asked) if asked == self.duration_min => Some(asked),
            Some(asked) => self.allowed_durations_min.contains(&asked).then_some(asked),
        }
    }

    /// The row narrowed to the hosts a booking is bound to (a move keeps its hosts): one host routes `Either`,
    /// several `Both`.
    ///
    /// # Errors
    /// `InvalidConfig` when no host is named or a named host is not on the row.
    pub fn bound_to_hosts(&self, hosts: &[String]) -> Result<Self, BookingRefusal> {
        let known: std::collections::BTreeSet<&str> = self.hosts.iter().map(|host| host.host_ref.as_str()).collect();
        if hosts.is_empty() || hosts.iter().any(|named| !known.contains(named.as_str())) {
            return Err(BookingRefusal::InvalidConfig("bound booking hosts are unavailable".to_owned()));
        }
        let named: std::collections::BTreeSet<&str> = hosts.iter().map(String::as_str).collect();
        let mut bound = self.clone();
        bound.hosts.retain(|host| named.contains(host.host_ref.as_str()));
        bound.routing = if hosts.len() == 1 { RoutingMode::Either } else { RoutingMode::Both };
        Ok(bound)
    }
}

/// The lengths rule: empty, or 1 to `max_lengths` positive lengths, strictly ascending, holding the default.
#[must_use]
pub fn allowed_durations_defect(allowed: &[u16], default: u16, max_lengths: usize) -> Option<&'static str> {
    if allowed.is_empty() {
        return None;
    }
    if allowed.len() > max_lengths.min(ALLOWED_LENGTHS_CEILING)
        || allowed.contains(&0)
        || allowed.windows(2).any(|pair| pair[0] >= pair[1])
        || allowed.binary_search(&default).is_err()
    {
        return Some("booking allowed_durations_min must be 1 to max_lengths positive lengths, ascending, holding duration_min");
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::deposit_terms::DepositRefundRule;

    pub(crate) fn host(host_ref: &str, zone: &str, hours: Vec<WeeklyWallWindow>) -> HostHours {
        HostHours {
            host_ref: host_ref.to_owned(),
            calendar_refs: vec![format!("calendar-of-{host_ref}")],
            host_tz: zone.to_owned(),
            working_hours: hours,
            preferred_hours: Vec::new(),
        }
    }

    pub(crate) fn every_day(start_minute: u16, end_minute: u16) -> Vec<WeeklyWallWindow> {
        (0..7).map(|weekday| WeeklyWallWindow { weekday, start_minute, end_minute }).collect()
    }

    pub(crate) fn event_type(hosts: Vec<HostHours>) -> EventType {
        EventType {
            key: "intro".to_owned(),
            duration_min: 30,
            allowed_durations_min: Vec::new(),
            slot_step_min: 30,
            pre_buffer_min: 0,
            post_buffer_min: 0,
            min_notice_secs: 0,
            booking_window_secs: 30 * 86_400,
            daily_cap: None,
            weekly_cap: None,
            routing: RoutingMode::Either,
            hosts,
            flex_with_ordinary: false,
            flex_windows: Vec::new(),
            deposit: None,
        }
    }

    fn valid() -> EventType {
        event_type(vec![host("host-a", "UTC", every_day(540, 1_020))])
    }

    #[test]
    fn the_event_types_rules_refuse_in_the_old_order() {
        type BreakRule = fn(&mut EventType);
        let cases: Vec<(BreakRule, &str)> = vec![
            (|row| row.key = "  ".to_owned(), "non-blank"),
            (|row| row.duration_min = 0, "duration_min must be positive"),
            (|row| row.allowed_durations_min = vec![15, 45], "allowed_durations_min"),
            (|row| row.slot_step_min = 0, "slot_step_min"),
            (|row| row.booking_window_secs = MAX_BOOKING_WINDOW_SECS + 1, "366 days"),
            (|row| row.hosts.clear(), "at least one host"),
            (|row| row.hosts[0].host_tz.clear(), "host_tz"),
            (|row| row.hosts[0].calendar_refs.clear(), "at least one calendar"),
            (|row| row.hosts[0].working_hours[0].weekday = 7, "weekday"),
            (|row| row.hosts[0].working_hours[0].end_minute = 1_441, "wall window"),
            (|row| row.flex_with_ordinary = true, "needs flex windows"),
            (|row| row.hosts.push(row.hosts[0].clone()), "unique"),
            (
                |row| {
                    row.deposit = Some(DepositTerms {
                        amount_minor: 0,
                        currency: "eur".to_owned(),
                        refund: DepositRefundRule::default(),
                    });
                },
                "deposit amount_minor",
            ),
        ];
        for (break_rule, expected) in cases {
            let mut row = valid();
            break_rule(&mut row);
            let defect = row.defect(DEFAULT_MAX_LENGTHS).expect(expected);
            assert!(defect.contains(expected), "{defect} for {expected}");
        }
        assert_eq!(valid().defect(DEFAULT_MAX_LENGTHS), None);
    }

    #[test]
    fn the_lengths_rule_follows_its_setting() {
        assert_eq!(allowed_durations_defect(&[15, 30, 45], 30, 3), None);
        assert!(allowed_durations_defect(&[15, 30, 45], 30, 2).is_some());
        assert!(allowed_durations_defect(&[30, 15], 30, 8).is_some());
        assert!(allowed_durations_defect(&[0, 30], 30, 8).is_some());
    }

    #[test]
    fn a_length_not_offered_has_no_slot_and_never_falls_back_to_the_default() {
        let mut row = valid();
        row.allowed_durations_min = vec![15, 30];
        assert_eq!(row.offered_duration_min(None), Some(30));
        assert_eq!(row.offered_duration_min(Some(15)), Some(15));
        assert_eq!(row.offered_duration_min(Some(45)), None);
    }

    #[test]
    fn binding_to_hosts_narrows_the_row_and_sets_the_routing() {
        let mut row = valid();
        row.hosts.push(host("host-b", "UTC", every_day(540, 1_020)));
        let one = row.bound_to_hosts(&["host-b".to_owned()]).unwrap();
        assert_eq!((one.hosts.len(), one.routing), (1, RoutingMode::Either));
        let both = row.bound_to_hosts(&["host-a".to_owned(), "host-b".to_owned()]).unwrap();
        assert_eq!((both.hosts.len(), both.routing), (2, RoutingMode::Both));
        assert!(row.bound_to_hosts(&[]).is_err());
        assert!(row.bound_to_hosts(&["host-c".to_owned()]).is_err());
    }
}
