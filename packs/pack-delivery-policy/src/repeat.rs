//! The key of "the same thing" for a repeat (old `outbound_chokepoint/dedupe.rs`, lines 94 to 176). Pure.
//!
//! Kept: an empty key checks nothing; the key is bound to its channel.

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
