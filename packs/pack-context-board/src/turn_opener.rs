//! The turn opener: the line that closes the log with the moment of the turn, and its wake form. Pure.
//!
//! SIGNATURES ONLY: the bodies are ported behind them.
#![allow(unused_variables)]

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
    todo!("ported behind this signature")
}

/// The wake opener: the same clock, the cause, and `response="optional"`.
pub fn turn_wake_line(at: Moment, wake: TurnWake) -> String {
    todo!("ported behind this signature")
}

/// The wake opener of one delivered batch: a task wake if any wake names neither a review nor a room; else a room
/// wake if any names a room; else a review wake; `None` for an empty batch.
pub fn wake_batch_opener(wakes: &[WakeSeen], at: Moment) -> Option<String> {
    todo!("ported behind this signature")
}

/// Whether `text` is one opener line exactly as [`turn_opener_line`] renders it.
pub fn is_turn_opener_line(text: &str) -> bool {
    todo!("ported behind this signature")
}
