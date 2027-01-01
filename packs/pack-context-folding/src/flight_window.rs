// PORTED FROM crates/oneiron/src/compaction/conversation.rs @ fc850abbb26
//! The window one fold takes from a log's foldable turns: the longest run of whole turns whose rendered input fits
//! the writer's room with the agent's own pins; or, when not even the first turn fits alone, that turn alone, read in
//! pieces (`turn_pieces`). A pin of the agent's profile is never dropped (FIX 9837): a turn that brings one that does
//! not fit ends the window before it, and when the first turn's pins do not fit the log stays raw.
//!
//! Pure: the window is a slice of turn texts in order; the caller measures a rendered request over its first turns
//! (`TurnsTokens`) and owns the tokenizer.

use std::collections::BTreeSet;

use crate::turn_pieces::{RequestTokens, TurnPieces, plan_turn_pieces};

/// The most pins an agent's profile holds for one fold. A ceiling that keeps the process alive (each pin is searched
/// for in every turn of the window); a profile with more is refused by name, never cut, as a pin is never dropped.
pub const MAX_PROFILE_PINS: usize = 1024;

/// The rendered input tokens of one request over the window's first `turns` turns beside `pins`, with the fold's
/// reply budget, on its costliest try.
pub type TurnsTokens<'a> = &'a dyn Fn(usize, &[String]) -> u64;

/// Why no window could be sized; the log stays raw for the turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightWindowRefusal {
    /// The first turn holds the agent's own pins, and they do not fit one summary or the writer's input beside it.
    PinsDoNotFit,
    /// The first turn does not fit the writer's input beside its reply even alone, and no reading in pieces fits:
    /// that turn heads every later window, so the log stays raw while the writer's room stays the same.
    TurnPastInputRoom,
    /// The profile holds more pins than `MAX_PROFILE_PINS`.
    ProfilePinsOverCeiling,
}

impl FlightWindowRefusal {
    /// The stable name a log line carries.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PinsDoNotFit => "pins_do_not_fit",
            Self::TurnPastInputRoom => "turn_past_input_room",
            Self::ProfilePinsOverCeiling => "profile_pins_over_ceiling",
        }
    }
}

/// The window one fold takes: its first `turns` turns, the pins they hold, and the plan of pieces when it is one turn
/// past the writer's room.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlightWindow {
    pub turns: usize,
    pub pins: Vec<String>,
    pub pieces: Option<TurnPieces>,
}

/// The window one fold takes from `turns` (each turn's text, in order) on a writer whose input holds `room` beside a
/// reply of `budget` (no bound when `None`), with the agent's own `profile` pins, which are mandatory: the longest run
/// of whole turns that fits with its pins; or, when not even the first turn fits alone, that turn alone, read in
/// pieces whose summaries clear the check's `floor`, each piece sized on the writer's room beside its own summary,
/// `piece_room`.
#[expect(clippy::too_many_arguments, reason = "the sizes, the pins and the caller's measures are plain values, as the old code had them")]
pub fn size_flight_window(
    turns: &[&str],
    profile: &[String],
    budget: u64,
    room: Option<u64>,
    floor: u64,
    piece_room: impl Fn(u64) -> Option<u64>,
    measure_turns: TurnsTokens<'_>,
    measure_piece: RequestTokens<'_>,
    count_tokens: &dyn Fn(&str) -> u64,
) -> Result<FlightWindow, FlightWindowRefusal> {
    use FlightWindowRefusal as Why;
    if profile.len() > MAX_PROFILE_PINS {
        return Err(Why::ProfilePinsOverCeiling);
    }
    if let Some(held) = turns_within(turns.len(), room, measure_turns) {
        return turns_with_pins(&turns[..held], profile, budget, room, measure_turns, count_tokens)
            .map(|(turns, pins)| FlightWindow { turns, pins, pieces: None })
            .ok_or(Why::PinsDoNotFit);
    }
    let Some(first) = turns.first() else {
        return Err(Why::TurnPastInputRoom);
    };
    let pins = profile_pins(&turns[..1], profile);
    if count_tokens(&pins.join("\n")) > budget {
        return Err(Why::PinsDoNotFit);
    }
    room.and_then(|room| plan_turn_pieces(first, &pins, budget, room, floor, piece_room, measure_piece, count_tokens))
        .map(|plan| FlightWindow { turns: 1, pins, pieces: Some(plan) })
        .ok_or(Why::TurnPastInputRoom)
}

impl FlightWindow {
    /// Whether `pins` (the profile's and the lines a hook before the fold adds) fit this window: one summary of
    /// `budget` holds them, and the writer's input holds the window beside them (the plan of pieces, when it is one).
    #[expect(clippy::too_many_arguments, reason = "the sizes, the pins and the caller's measures are plain values, as the old code had them")]
    pub fn pins_fit(
        &self,
        first_turn: &str,
        pins: &[String],
        budget: u64,
        room: Option<u64>,
        measure_turns: TurnsTokens<'_>,
        measure_piece: RequestTokens<'_>,
        count_tokens: &dyn Fn(&str) -> u64,
    ) -> bool {
        count_tokens(&pins.join("\n")) <= budget
            && match &self.pieces {
                Some(plan) => plan.fits(first_turn, pins, budget, measure_piece),
                None => room.is_none_or(|room| measure_turns(self.turns, pins) <= room),
            }
    }
}

/// The longest run of the first of `count` turns whose rendered input fits `room`: all of them when they fit whole or
/// nothing bounds them. `None` when not even the first turn fits: that turn then flies alone, read in pieces. The rest
/// waits for a later fold.
pub fn turns_within(count: usize, room: Option<u64>, measure_turns: TurnsTokens<'_>) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let fits = |turns: usize| room.is_none_or(|room| measure_turns(turns, &[]) <= room);
    if fits(count) {
        return Some(count);
    }
    // Whole turns only: the largest count that fits, by halves.
    let (mut held, mut over) = (0, count);
    while over - held > 1 {
        let mid = held + (over - held) / 2;
        if fits(mid) {
            held = mid;
        } else {
            over = mid;
        }
    }
    (held > 0).then_some(held)
}

/// The agent's own literal pins `turns` hold word for word, each once, in the profile's order.
pub fn profile_pins(turns: &[&str], profile: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut pins = Vec::new();
    for pin in profile.iter().take(MAX_PROFILE_PINS) {
        let held = !pin.trim().is_empty() && turns.iter().any(|turn| turn.contains(pin.as_str()));
        if held && seen.insert(pin.as_str()) {
            pins.push(pin.clone());
        }
    }
    pins
}

/// The longest whole-turn prefix of `turns` whose own profile pins fit one summary of `budget` and the writer's input
/// beside it, with those pins: a pin is never dropped, so a turn that brings one that does not fit ends the window
/// before it. `None` when not even the first turn's fit.
pub fn turns_with_pins(
    turns: &[&str],
    profile: &[String],
    budget: u64,
    room: Option<u64>,
    measure_turns: TurnsTokens<'_>,
    count_tokens: &dyn Fn(&str) -> u64,
) -> Option<(usize, Vec<String>)> {
    let fits = |held: usize| {
        if held == 0 {
            return None;
        }
        let pins = profile_pins(&turns[..held], profile);
        (count_tokens(&pins.join("\n")) <= budget && room.is_none_or(|room| measure_turns(held, &pins) <= room))
            .then_some(pins)
    };
    if let Some(pins) = fits(turns.len()) {
        return Some((turns.len(), pins));
    }
    // Whole turns only: the largest count whose pins fit, by halves.
    let (mut held, mut over, mut kept) = (0, turns.len(), None);
    while over - held > 1 {
        let mid = held + (over - held) / 2;
        match fits(mid) {
            Some(pins) => {
                held = mid;
                kept = Some(pins);
            }
            None => over = mid,
        }
    }
    kept.map(|pins| (held, pins))
}
