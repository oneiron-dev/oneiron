//! The key of "the same thing" for a repeat (old `outbound_chokepoint/dedupe.rs`, lines 94 to 176). Pure.
//!
//! Kept: an empty key checks nothing; the key is bound to its channel; a send still in flight suppresses a second
//! whatever the time ("an uncertain attempt cannot be released by elapsed time"); else a second inside the cooldown
//! is dropped with a receipt (FIX 4747). Changed by the brief: a send that failed suppresses nothing, and no
//! reservation is kept: the earlier sends are read from the delivery rows (CHOICE[deliv-2]). A cooldown of 0 is off.

/// The same thing to the same person on the same channel: the platform, the conversation, the turn and the word.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RepeatKey {
    pub platform: String,
    pub thread: Vec<u8>,
    pub turn: Vec<u8>,
    pub word: String,
}

impl RepeatKey {
    /// `None` when a part is empty: such a send is checked for no repeat (old `key`: an empty dedupe key).
    pub fn new(platform: &str, thread: &[u8], turn: &[u8], word: &str) -> Option<RepeatKey> {
        let empty = platform.trim().is_empty() || thread.is_empty() || turn.is_empty() || word.trim().is_empty();
        (!empty).then(|| RepeatKey { platform: platform.to_owned(), thread: thread.to_vec(), turn: turn.to_vec(), word: word.to_owned() })
    }
}

/// Where an earlier send of the same key stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Earlier {
    /// Not settled yet (waiting, sending, unknown, held).
    InFlight,
    /// It left (delivered).
    Left,
    /// It did not leave (failed, cancelled, suppressed): it suppresses nothing.
    DidNotLeave,
}

/// True when a send of a key with these earlier sends (state, made at, in seconds) is a repeat at `now_s`.
pub fn is_repeat(earlier: &[(Earlier, u64)], now_s: u64, cooldown_s: i64) -> bool {
    if cooldown_s <= 0 {
        return false;
    }
    let cooldown = cooldown_s as u64;
    earlier.iter().any(|(state, at)| match state {
        Earlier::InFlight => true,
        Earlier::Left => now_s < at.saturating_add(cooldown),
        Earlier::DidNotLeave => false,
    })
}
