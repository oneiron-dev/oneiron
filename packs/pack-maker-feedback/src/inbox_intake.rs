// PORTED FROM crates/oneiron-server/src/api/feedback_inbox/flood.rs @ fc850abbb26 (lines 1-104) and the note rules
// of crates/oneiron-server/src/api/feedback_inbox.rs (lines 50-80, 209-231)
//! What arrives from outside, before it lands: a plain note has words, its category is read only from the closed
//! list (any other is ignored), and the flood keys are the only refusal (ARCH-0056 `#open-inbox`). Notes are
//! counted per sender and for the inbox as a whole in hour-long windows; past either count a note is shed until
//! the window turns. A shed note is not counted, so the window never holds more senders than it admits. The
//! window is a value the caller keeps (a row or the host); the moment is an argument.

use std::collections::HashMap;

use crate::bundle_codec::FeedbackCategory;

/// The length of a flood window, in seconds.
pub const FLOOD_WINDOW_SECONDS: u64 = 3_600;
/// Default of `feedback.inbox.flood.per_sender`.
pub const DEFAULT_FLOOD_PER_SENDER: u32 = 20;
/// Default of `feedback.inbox.flood.all`.
pub const DEFAULT_FLOOD_ALL: u32 = 2_000;

/// A plain note as it lands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlainNote {
    pub text: String,
    pub category: Option<FeedbackCategory>,
}

/// Why a plain note lands nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteRefused {
    /// Blank or absent text.
    NoText,
}

/// A plain note from its fields: words are required; a category the bundle's list does not name is ignored.
pub fn plain_note(text: Option<String>, category: Option<&str>) -> Result<PlainNote, NoteRefused> {
    let text = text.unwrap_or_default();
    if text.trim().is_empty() {
        return Err(NoteRefused::NoText);
    }
    let category = category.and_then(|named| serde_json::from_value(serde_json::Value::from(named)).ok());
    Ok(PlainNote { text, category })
}

/// A sender's address as 16 bytes: an IPv6 address, or an IPv4 address mapped into IPv6 (`::ffff:a.b.c.d`).
pub type SenderAddress = [u8; 16];

/// The bucket a sender's address is charged to: an IPv6 sender by its /64, which one host or one home network is
/// usually handed whole; an IPv4 address (mapped) whole. An unknown address is the one shared bucket `None`.
#[must_use]
pub fn sender_bucket(address: Option<SenderAddress>) -> Option<SenderAddress> {
    address.map(|bytes| {
        let ipv4_mapped = bytes[..10].iter().all(|b| *b == 0) && bytes[10] == 0xff && bytes[11] == 0xff;
        if ipv4_mapped {
            bytes
        } else {
            let mut prefix = [0; 16];
            prefix[..8].copy_from_slice(&bytes[..8]);
            prefix
        }
    })
}

/// One flood window: when it started, and the notes admitted in it, in all and per sender's bucket.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FloodWindow {
    pub started_at: u64,
    pub all: u32,
    pub by_sender: HashMap<Option<SenderAddress>, u32>,
}

/// A note past the cap: nothing was stored; retry after this many whole seconds (at least 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shed {
    pub retry_after_seconds: u64,
}

impl FloodWindow {
    /// Counts one note from `sender` (its [`sender_bucket`]) at `now` (seconds), or sheds it. A window an hour old
    /// or more starts again at `now`.
    pub fn admit(&mut self, sender: Option<SenderAddress>, now: u64, per_sender: u32, all: u32) -> Result<(), Shed> {
        self.admit_bucket(sender_bucket(sender), now, per_sender, all)
    }

    /// The same count for a bucket its keeper already made (the body keeps a fingerprint of the sender's bucket,
    /// never the address).
    pub fn admit_bucket(&mut self, key: Option<SenderAddress>, now: u64, per_sender: u32, all: u32) -> Result<(), Shed> {
        if now.saturating_sub(self.started_at) >= FLOOD_WINDOW_SECONDS {
            *self = Self { started_at: now, ..Self::default() };
        }
        let sent = self.by_sender.get(&key).copied().unwrap_or(0);
        if self.all >= all || sent >= per_sender {
            let left = FLOOD_WINDOW_SECONDS.saturating_sub(now.saturating_sub(self.started_at));
            return Err(Shed { retry_after_seconds: left.max(1) });
        }
        self.all += 1;
        self.by_sender.insert(key, sent + 1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_needs_words_and_an_unknown_category_is_ignored() {
        assert_eq!(plain_note(None, None), Err(NoteRefused::NoText));
        assert_eq!(plain_note(Some("  \n".to_owned()), Some("bug")), Err(NoteRefused::NoText));
        let note = plain_note(Some("it hurts".to_owned()), Some("papercut")).expect("words");
        assert_eq!(note.category, Some(FeedbackCategory::Papercut));
        let note = plain_note(Some("it hurts".to_owned()), Some("urgent!!")).expect("words");
        assert_eq!(note.category, None);
    }

    fn v6(groups: [u16; 8]) -> SenderAddress {
        let mut bytes = [0; 16];
        for (i, group) in groups.iter().enumerate() {
            bytes[2 * i..2 * i + 2].copy_from_slice(&group.to_be_bytes());
        }
        bytes
    }

    fn v4(octets: [u8; 4]) -> SenderAddress {
        let mut bytes = [0; 16];
        bytes[10] = 0xff;
        bytes[11] = 0xff;
        bytes[12..].copy_from_slice(&octets);
        bytes
    }

    #[test]
    fn an_ipv6_sender_is_counted_by_its_slash_64() {
        let a = v6([0x2001, 0xdb8, 1, 2, 0xaaaa, 0, 0, 1]);
        let b = v6([0x2001, 0xdb8, 1, 2, 0xbbbb, 0, 0, 9]);
        let c = v6([0x2001, 0xdb8, 1, 3, 0, 0, 0, 1]);
        assert_eq!(sender_bucket(Some(a)), sender_bucket(Some(b)));
        assert_ne!(sender_bucket(Some(a)), sender_bucket(Some(c)));
        assert_eq!(sender_bucket(Some(v4([192, 0, 2, 7]))), Some(v4([192, 0, 2, 7])), "an IPv4 sender whole");
        assert_ne!(sender_bucket(Some(v4([192, 0, 2, 7]))), sender_bucket(Some(v4([192, 0, 2, 8]))));
    }

    #[test]
    fn past_either_count_a_note_is_shed_until_the_window_turns() {
        let (one, two) = (v4([192, 0, 2, 1]), v4([192, 0, 2, 2]));
        let mut window = FloodWindow { started_at: 1_000, ..FloodWindow::default() };
        assert_eq!(window.admit(Some(one), 1_000, 2, 3), Ok(()));
        assert_eq!(window.admit(Some(one), 1_010, 2, 3), Ok(()));
        assert_eq!(window.admit(Some(one), 1_100, 2, 3), Err(Shed { retry_after_seconds: 3_500 }));
        assert_eq!(window.admit(Some(two), 1_100, 2, 3), Ok(()));
        assert_eq!(window.admit(None, 1_200, 2, 3), Err(Shed { retry_after_seconds: 3_400 }), "the inbox's own count");
        assert_eq!(window.all, 3, "a shed note is not counted");
        assert_eq!(window.admit(Some(one), 4_600, 2, 3), Ok(()), "the window turned");
        assert_eq!(window.all, 1);
    }
}
