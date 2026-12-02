//! The ladder: now, quieter, later. Ported from old `delivery_window/evaluate.rs`, `window.rs`, `context.rs` and
//! the rule of `claims.rs` (`restricts`, `restriction_at`). Pure: values in, a decision out.
//!
//! Kept: with no restricting window the send goes now; else the most restrictive wins (no known end first, then the
//! latest end, then a stated row over an inferred one, then the kind of the member as the old predicate, then the
//! reason); an interrupt becomes the quiet form where one exists and is held to the window's edge where none does; an
//! ambient send is never held; a window is minutes of the day in the person's zone and may wrap over midnight; a zone
//! named by a name falls back to the offset the member carries and keeps the nominal end (old
//! `outbound/window_door.rs`, `DoorClock::sample`; old `window.rs`, `retry_at_after_zoned`); a send a person picked
//! is judged on the interrupt rung so that its row stays as evidence, and is not held (old `window_door.rs`,
//! `evaluation_verb_class`). Dropped: the APNs levels (a platform says its quiet form in its own `describe`).

use crate::forms::{Unread, window_fields as f};
use crate::member_words as w;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;

/// Minutes in a day.
pub const MINUTES_PER_DAY: u16 = 1440;
/// The widest offset east or west of UTC a member may carry, in minutes (14 hours).
const MAX_OFFSET_MINUTES: i64 = 14 * 60;
/// The most minute edges the walk to a window's end takes (a window is shorter than a day; a fold adds an hour).
const WALK_LIMIT_MINUTES: u64 = 2 * 1440;

/// A span of minutes of the day, `from != to`, both below 1440; `to < from` wraps over midnight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub from: u16,
    pub to: u16,
}

impl Span {
    /// The old `DeliveryWindowTimeWindow::new`: both below 1440 and different.
    pub fn new(from: u16, to: u16) -> Option<Span> {
        (from < MINUTES_PER_DAY && to < MINUTES_PER_DAY && from != to).then_some(Span { from, to })
    }

    /// The old `contains`: a minute at or past 1440 is in no span.
    pub fn contains(self, minute: u16) -> bool {
        if minute >= MINUTES_PER_DAY {
            return false;
        }
        if self.from < self.to { minute >= self.from && minute < self.to } else { minute >= self.from || minute < self.to }
    }

    /// The old `retry_at_after`: the nominal end, in seconds, from `now_s` at local `minute`; none outside the span.
    pub fn nominal_end(self, now_s: u64, minute: u16) -> Option<u64> {
        if !self.contains(minute) {
            return None;
        }
        let until_end = if self.from < self.to || minute < self.from {
            self.to.saturating_sub(minute)
        } else {
            MINUTES_PER_DAY.saturating_sub(minute).saturating_add(self.to)
        };
        Some(now_s.saturating_add(u64::from(until_end) * 60))
    }
}

/// A zone: a fixed offset east of UTC in minutes, or a name with the offset the member carries for it. This build
/// walks no named zone's own offsets (DELIV-N3): a name is read at its carried offset, with the nominal end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Zone {
    Fixed(i32),
    Named { name: String, carried: i32 },
}

impl Zone {
    /// `UTC`, `+09:00`, `-05:30`; another text is a name, read at `carried` (none: the zone does not read).
    pub fn parse(text: &str, carried: Option<i32>) -> Option<Zone> {
        let text = text.trim();
        if text.eq_ignore_ascii_case("utc") || text == "Z" {
            return Some(Zone::Fixed(0));
        }
        let fixed = (|| {
            let (sign, rest) = match text.as_bytes().first()? {
                b'+' => (1, &text[1..]),
                b'-' => (-1, &text[1..]),
                _ => return None,
            };
            let (h, m) = rest.split_once(':')?;
            if h.len() != 2 || m.len() != 2 {
                return None;
            }
            let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
            (h <= 14 && m < 60).then_some(sign * (h * 60 + m))
        })();
        match fixed {
            Some(minutes) => Some(Zone::Fixed(minutes)),
            None => carried.map(|carried| Zone::Named { name: text.to_owned(), carried }),
        }
    }

    /// The offset in minutes at `at_s` (a name: its carried offset, at every moment).
    pub fn offset_at(&self, _at_s: u64) -> i32 {
        match self {
            Zone::Fixed(minutes) | Zone::Named { carried: minutes, .. } => *minutes,
        }
    }
}

/// The local minute of the day at `at_s` under `offset` minutes (old `calendar::tz::local_minute_of_day_at`).
pub fn local_minute(at_s: u64, offset: i32) -> u16 {
    let minutes = (at_s / 60) as i64 + i64::from(offset);
    minutes.rem_euclid(i64::from(MINUTES_PER_DAY)) as u16
}

/// One member of `delivery.window`, read from its `Value::Map`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Window {
    pub span: Option<Span>,
    pub zone: Zone,
    pub states: Vec<String>,
    pub platform: Option<String>,
    pub stated: bool,
    /// The member's kind, the old predicate: `channel_window`, `context_window` or `quiet_window`.
    pub kind: &'static str,
    pub reason: String,
}

impl Window {
    /// Reads one member, or names why it does not read (old `DeliveryWindowTimeWindow::new` and `from_claim_body`
    /// refused it at the write; the key's value is not checked when it is set: DELIV-N5).
    pub fn read(value: &Value) -> Result<Window, Name> {
        let Value::Map(map) = value else { return Err(w::UNREADABLE) };
        let minute = |key: &str| match map.get(key) {
            None => Ok(None),
            Some(Value::Int(n)) if (0..i64::from(MINUTES_PER_DAY)).contains(n) => Ok(Some(*n as u16)),
            Some(Value::Int(_)) => Err(w::MINUTE_OUT_OF_RANGE),
            Some(_) => Err(w::UNREADABLE),
        };
        let text = |key: &str| match map.get(key) {
            Some(Value::Text(t)) => Ok(Some(t.clone())),
            None => Ok(None),
            _ => Err(w::UNREADABLE),
        };
        let span = match (minute(f::FROM)?, minute(f::TO)?) {
            (Some(from), Some(to)) => Some(Span::new(from, to).ok_or(w::EMPTY_SPAN)?),
            (None, None) => None,
            _ => return Err(w::UNREADABLE),
        };
        let states = match map.get(f::STATES) {
            None => Vec::new(),
            Some(Value::List(items)) => items
                .iter()
                .map(|v| match v {
                    Value::Text(s) if f::STATE_NAMES.contains(&s.as_str()) => Ok(s.clone()),
                    Value::Text(_) => Err(w::UNKNOWN_STATE),
                    _ => Err(w::UNREADABLE),
                })
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(w::UNREADABLE),
        };
        if span.is_none() && states.is_empty() {
            return Err(w::UNREADABLE);
        }
        let stated = match map.get(f::STATED) {
            None => true,
            Some(Value::Bool(b)) => *b,
            _ => return Err(w::UNREADABLE),
        };
        let carried = match map.get(f::OFFSET) {
            None => None,
            Some(Value::Int(n)) if n.abs() <= MAX_OFFSET_MINUTES => Some(*n as i32),
            Some(_) => return Err(w::UNREADABLE),
        };
        let zone = Zone::parse(&text(f::ZONE)?.unwrap_or_else(|| "UTC".to_owned()), carried).ok_or(w::UNREADABLE)?;
        let platform = text(f::PLATFORM)?.map(|p| normalize_platform(&p));
        let kind = default_reason(span.is_some(), !states.is_empty(), platform.is_some());
        let reason = text(f::REASON)?.unwrap_or_else(|| kind.to_owned());
        Ok(Window { span, zone, states, platform, stated, kind, reason })
    }

    /// The old `restriction_at`: whether this member holds this send now, and to which end. A send a person picked
    /// is judged as an interrupt (its row stays as evidence; rung 1 of [`resolve`] lets it go).
    fn restriction(&self, send: &Send) -> Option<Restriction> {
        if !send.interrupts && !send.picked_by_sender {
            return None;
        }
        if let Some(platform) = &self.platform
            && send.platform.as_deref() != Some(platform.as_str())
        {
            return None;
        }
        if !self.states.is_empty() && !self.states.iter().any(|s| send.active_states.contains(s)) {
            return None;
        }
        let end = match self.span {
            None => None,
            Some(span) => Some(end_of(span, &self.zone, send.now_s, local_minute(send.now_s, self.zone.offset_at(send.now_s)))?),
        };
        Some(Restriction { end, stated: self.stated, kind: self.kind, reason: self.reason.clone() })
    }
}

/// The old `retry_at_after_zoned`: the first UTC minute edge after `now_s` that is outside the span under the zone's
/// offset at that edge (a fold can leave a window before its nominal end; a gap can skip it). The nominal end when
/// the walk finds none, and for a name, whose own offsets this build does not walk.
fn end_of(span: Span, zone: &Zone, now_s: u64, minute: u16) -> Option<u64> {
    let nominal = span.nominal_end(now_s, minute)?;
    if matches!(zone, Zone::Named { .. }) {
        return Some(nominal);
    }
    let mut at = (now_s / 60).checked_add(1).and_then(|m| m.checked_mul(60))?;
    for _ in 0..WALK_LIMIT_MINUTES {
        if !span.contains(local_minute(at, zone.offset_at(at))) {
            return Some(at);
        }
        at = at.checked_add(60)?;
    }
    Some(nominal)
}

/// The old `default_reason`.
fn default_reason(span: bool, states: bool, platform: bool) -> &'static str {
    match (span, states, platform) {
        (_, _, true) => "channel_window",
        (_, true, _) => "context_window",
        _ => "quiet_window",
    }
}

/// The old `normalize_channel_key`.
pub fn normalize_platform(value: &str) -> String {
    value.trim().to_ascii_lowercase().replace('-', "_")
}

/// One send, as the ladder judges it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Send {
    pub now_s: u64,
    pub platform: Option<String>,
    pub interrupts: bool,
    pub quiet_form: bool,
    pub active_states: Vec<String>,
    pub picked_by_sender: bool,
    /// `delivery.window.closed` is `wait`: no quiet form is taken.
    pub wait_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Restriction {
    end: Option<u64>,
    stated: bool,
    kind: &'static str,
    reason: String,
}

/// The old rank (`restriction_rank`): no known end first, then the latest end, then a stated row, then the kind (the
/// old predicate, whose names sort as these do), then the reason.
fn rank(r: &Restriction) -> (bool, u64, u8, &str, &str) {
    (r.end.is_none(), r.end.unwrap_or(0), if r.stated { 2 } else { 1 }, r.kind, r.reason.as_str())
}

/// What the ladder decides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Now,
    Quiet { reason: String },
    Held { until_s: Option<u64>, reason: String },
}

/// The decision observed against the rows, the one in effect, and whether a row matched (the receipt names it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub observed: Decision,
    pub effective: Decision,
    pub matched: bool,
}

/// The ladder (old `resolve` over `evaluate_with_evidence`).
pub fn resolve(send: &Send, windows: &[Window]) -> Resolution {
    let restrictions: Vec<Restriction> = windows.iter().filter_map(|w| w.restriction(send)).collect();
    let observed = match restrictions.iter().max_by(|a, b| rank(a).cmp(&rank(b))) {
        None => Decision::Now,
        Some(chosen) if send.quiet_form && !send.wait_only => Decision::Quiet { reason: chosen.reason.clone() },
        Some(chosen) => Decision::Held { until_s: chosen.end, reason: chosen.reason.clone() },
    };
    // Rung 1: a person who picked this moment is not held; the observed row stays as evidence.
    let effective = if send.picked_by_sender { Decision::Now } else { observed.clone() };
    Resolution { observed, effective, matched: !restrictions.is_empty() }
}

/// The members of `delivery.window` as handed (a `Value::List`): those that read, and each that does not, by its
/// position and the word that says why (it restricts nothing, and the answer names it).
pub fn members_of(value: Option<&Value>) -> (Vec<Window>, Vec<Unread>) {
    let (mut windows, mut unread) = (Vec::new(), Vec::new());
    let items = match value {
        Some(Value::List(items)) => items.as_slice(),
        _ => &[],
    };
    for (position, item) in items.iter().enumerate() {
        match Window::read(item) {
            Ok(window) => windows.push(window),
            Err(word) => unread.push(Unread { position: position as u32, word }),
        }
    }
    (windows, unread)
}

/// The old door's `most_restrictive_delivery_window_decision` (`outbound/window_door.rs`): a decision carried from
/// the draft and the decision of the live rows merge to the more restrictive (now < quiet < held; of two holds, no
/// known end, else the later end). On a tie the decision carried stays. FIX 8819's rank of push levels went with
/// the levels; FIX 7961's table of platforms went to each platform's `describe`.
pub fn more_restrictive(carried: Decision, live: Decision) -> Decision {
    fn rank(d: &Decision) -> (u8, bool, u64) {
        match d {
            Decision::Now => (0, false, 0),
            Decision::Quiet { .. } => (2, false, 0),
            Decision::Held { until_s, .. } => (3, until_s.is_none(), until_s.unwrap_or(0)),
        }
    }
    if rank(&live) > rank(&carried) { live } else { carried }
}
