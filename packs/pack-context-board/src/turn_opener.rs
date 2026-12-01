// PORTED FROM crates/oneiron/src/context_board/turn_opener.rs @ fc850abbb26
//! The turn opener: the line that closes the log with the moment of the turn, and its wake form. Pure: the moment
//! is handed in. Protocol text of the engine's own, like the frame's envelope: a tag whose leaves are the moment
//! and the cause, never a sentence. A session an event started opens with the wake form: the same clock, the
//! event's cause and `response="optional"`; the tag is not a claim of a room's turn.

use core_pack_api::rows::scope::Moment;

/// What started a session the wake opener closes: a closed set, never read from a sender's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnWake {
    Inbox,
    Review,
    Task,
    Room,
    Channel,
}

impl TurnWake {
    /// The value of the tag's `wake` attribute.
    pub const fn as_str(self) -> &'static str {
        match self {
            TurnWake::Inbox => "inbox",
            TurnWake::Review => "review",
            TurnWake::Task => "task",
            TurnWake::Room => "room",
            TurnWake::Channel => "channel",
        }
    }
}

/// What the wake form asks of a model, stated once for every grammar a woken model reads. The tag carries none
/// of it.
pub const TURN_WAKE_GRAMMAR: &str = "A turn that an event started closes with \
<turn now=\"…\" wake=\"…\" response=\"optional\"/>; wake names the event: inbox, review, task, \
room or channel. Read the live state first. To answer in a room, take the eligible claim first \
(rooms.claim, or the turn an accepted offer binds). HeldBy or NotAddressed means no ordinary \
room reply. response=\"optional\" is about speech only: no room output and an empty channel \
reply are valid completions.";

/// What one delivered wake names, as far as the opener reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WakeSeen {
    /// The wake names a review.
    pub review: bool,
    /// The wake names a room turn.
    pub room: bool,
}

/// The opener of a turn admitted at `at`: `<turn now="…"/>`, the moment in UTC to the second.
pub fn turn_opener_line(at: Moment) -> String {
    format!("<turn now=\"{}\"/>", utc_second(at))
}

/// The wake opener: the same clock, the cause, and `response="optional"`.
pub fn turn_wake_line(at: Moment, wake: TurnWake) -> String {
    format!("<turn now=\"{}\" wake=\"{}\" response=\"optional\"/>", utc_second(at), wake.as_str())
}

/// The wake opener of one delivered batch: a task wake if any wake names neither a review nor a room; else a room
/// wake if any names a room; else a review wake; `None` for an empty batch.
pub fn wake_batch_opener(wakes: &[WakeSeen], at: Moment) -> Option<String> {
    if wakes.is_empty() {
        return None;
    }
    let wake = if wakes.iter().any(|wake| !wake.review && !wake.room) {
        TurnWake::Task
    } else if wakes.iter().any(|wake| wake.room) {
        TurnWake::Room
    } else {
        TurnWake::Review
    };
    Some(turn_wake_line(at, wake))
}

/// The moment in UTC to the second, RFC 3339 with a `Z`; a moment no calendar holds reads as the epoch.
fn utc_second(at: Moment) -> String {
    let seconds = i64::try_from(at.0 / 1_000).unwrap_or(i64::MAX);
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(|| "1970-01-01T00:00:00Z".to_owned(), |stamp| stamp.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Whether `text` is one opener line exactly as [`turn_opener_line`] renders it.
pub fn is_turn_opener_line(text: &str) -> bool {
    text.strip_prefix("<turn now=\"").and_then(|rest| rest.strip_suffix("\"/>")).is_some_and(|now| chrono::DateTime::parse_from_rfc3339(now).is_ok())
}
