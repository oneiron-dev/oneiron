// PORTED FROM crates/oneiron/src/thread_passport/vault_doors.rs @ fc850abbb26
// (with thread_passport/graph.rs `logical_rows` and `PassportPinKey`, and the key forms of
// crates/oneiron-store/src/write_envelope/thread_claim/mod.rs that a passport is keyed by)
//! The passport: one mask for one thread (CHID-I1).
//!
//! One passport for an address and a message's own id; recording it again is the same row. The thread's first
//! recorded passport pins the mask and nothing later moves it; a request, or later evidence, that wears another
//! mask is told back as a conflict, never turned into a flip of the sender mid-thread. The joining of messages
//! into one thread by References and In-Reply-To is not here: the thread is `mail`'s or `channels`' row.

use std::collections::BTreeMap;

/// The longest message id (RFC 5322 2.1.1, the line bound).
pub const MAX_MESSAGE_ID_BYTES: usize = 998;
/// The longest thread key.
pub const MAX_THREAD_KEY_BYTES: usize = 512;

/// Why a passport's key is out of form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassportKeyRefusal {
    MessageIdEmpty,
    MessageIdOver998Bytes,
    MessageIdControlOrSpace,
    MessageIdBracket,
    ThreadEmpty,
    ThreadOver512Bytes,
    ThreadControlOrSpace,
}

impl PassportKeyRefusal {
    /// The word the refusal is told by.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::MessageIdEmpty => "identity.message_id_empty",
            Self::MessageIdOver998Bytes => "identity.message_id_over_998_bytes",
            Self::MessageIdControlOrSpace => "identity.message_id_control_or_space",
            Self::MessageIdBracket => "identity.message_id_bracket",
            Self::ThreadEmpty => "identity.thread_empty",
            Self::ThreadOver512Bytes => "identity.thread_over_512_bytes",
            Self::ThreadControlOrSpace => "identity.thread_control_or_space",
        }
    }
}

/// A message's own id in the form a passport is keyed by: outer ASCII space trimmed, one pair of angle brackets
/// taken off.
///
/// # Errors
/// The first [`PassportKeyRefusal`] the id meets.
pub fn normalize_message_id(raw: &str) -> Result<String, PassportKeyRefusal> {
    let trimmed = raw.trim_matches(|c: char| c.is_ascii_whitespace());
    let unwrapped = trimmed.strip_prefix('<').and_then(|rest| rest.strip_suffix('>')).unwrap_or(trimmed);
    if unwrapped.is_empty() {
        return Err(PassportKeyRefusal::MessageIdEmpty);
    }
    if unwrapped.len() > MAX_MESSAGE_ID_BYTES {
        return Err(PassportKeyRefusal::MessageIdOver998Bytes);
    }
    if unwrapped.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(PassportKeyRefusal::MessageIdControlOrSpace);
    }
    if unwrapped.contains(['<', '>']) {
        return Err(PassportKeyRefusal::MessageIdBracket);
    }
    Ok(unwrapped.to_owned())
}

/// The form check of a thread's key.
///
/// # Errors
/// The first [`PassportKeyRefusal`] the key meets.
pub fn check_thread_key(thread: &str) -> Result<(), PassportKeyRefusal> {
    if thread.is_empty() {
        return Err(PassportKeyRefusal::ThreadEmpty);
    }
    if thread.len() > MAX_THREAD_KEY_BYTES {
        return Err(PassportKeyRefusal::ThreadOver512Bytes);
    }
    if thread.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(PassportKeyRefusal::ThreadControlOrSpace);
    }
    Ok(())
}

/// The face a thread wears: the address, who speaks behind it, and the mask worn, when one is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ThreadMask<I> {
    pub address: I,
    pub speaker: I,
    pub facet: Option<I>,
}

/// One passport row on a thread, as the spine read it. `recorded` orders the rows by when each was recorded
/// (the spine's sortable row key); `observed_at` is the moment the message was seen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassportSeen<I, R> {
    pub mask: ThreadMask<I>,
    pub message_id: String,
    pub observed_at: u64,
    pub recorded: R,
}

impl<I, R: Ord> PassportSeen<I, R> {
    /// The old pin key: the moment observed, then the message id, then the order recorded.
    fn observed_order(&self) -> (u64, &str, &R) {
        (self.observed_at, self.message_id.as_str(), &self.recorded)
    }
}

/// The mask a thread already wears, judged against what a caller wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskDecision<I> {
    /// No passport on the thread yet: the caller is free.
    Unset,
    /// The pinned mask, which the caller must wear.
    Keep(ThreadMask<I>),
    /// The request, or with no request the thread's earliest observed evidence, disagrees with the pin. Never a
    /// flip.
    Conflict { pinned: ThreadMask<I>, requested: ThreadMask<I> },
}

/// The sticky mask of one thread from its passports (held ones included: a held first passport still pins).
///
/// The first recorded passport pins; a passport recorded later whose observed moment (or message id, at an
/// equal moment) sorts ahead of it does not move the pin and is told back as a conflict when no mask is asked.
#[must_use]
pub fn sticky_mask<I: Copy + PartialEq, R: Ord>(
    passports: &[PassportSeen<I, R>],
    requested: Option<ThreadMask<I>>,
) -> MaskDecision<I> {
    let Some(pinned) = passports.iter().min_by(|a, b| a.recorded.cmp(&b.recorded)).map(|seen| seen.mask) else {
        return MaskDecision::Unset;
    };
    let observed_first = passports.iter().min_by(|a, b| a.observed_order().cmp(&b.observed_order())).map(|seen| seen.mask);
    match requested {
        Some(requested) if requested != pinned => MaskDecision::Conflict { pinned, requested },
        Some(_) => MaskDecision::Keep(pinned),
        None => match observed_first {
            Some(evidence) if evidence != pinned => MaskDecision::Conflict { pinned, requested: evidence },
            _ => MaskDecision::Keep(pinned),
        },
    }
}

/// One logical passport for each address and message id: the earliest observed, then the message id, then the
/// first recorded. The others stay as evidence.
#[must_use]
pub fn logical_passports<I: Copy + Ord, R: Ord>(passports: &[PassportSeen<I, R>]) -> Vec<&PassportSeen<I, R>> {
    let mut logical: BTreeMap<(I, &str), &PassportSeen<I, R>> = BTreeMap::new();
    for seen in passports {
        let key = (seen.mask.address, seen.message_id.as_str());
        if logical.get(&key).is_none_or(|prior| seen.observed_order() < prior.observed_order()) {
            logical.insert(key, seen);
        }
    }
    logical.into_values().collect()
}

/// Whether recording a passport for `address` and `message_id` writes a row: a replay of one already recorded
/// writes nothing and keeps every field of the first.
#[must_use]
pub fn passport_is_new<I: PartialEq, R>(passports: &[PassportSeen<I, R>], address: &I, message_id: &str) -> bool {
    !passports.iter().any(|seen| seen.mask.address == *address && seen.message_id == message_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask(address: u8) -> ThreadMask<u8> {
        ThreadMask { address, speaker: 9, facet: None }
    }

    fn seen(address: u8, message_id: &str, observed_at: u64, recorded: u32) -> PassportSeen<u8, u32> {
        PassportSeen { mask: mask(address), message_id: message_id.to_owned(), observed_at, recorded }
    }

    #[test]
    fn the_first_recorded_passport_pins_the_mask() {
        assert_eq!(sticky_mask::<u8, u32>(&[], None), MaskDecision::Unset);
        let rows = [seen(1, "m1", 10, 1), seen(1, "m2", 20, 2)];
        assert_eq!(sticky_mask(&rows, None), MaskDecision::Keep(mask(1)));
        assert_eq!(sticky_mask(&rows, Some(mask(1))), MaskDecision::Keep(mask(1)));
        assert_eq!(sticky_mask(&rows, Some(mask(2))), MaskDecision::Conflict { pinned: mask(1), requested: mask(2) });
    }

    #[test]
    fn evidence_recorded_later_but_observed_earlier_does_not_move_the_pin() {
        // Two machines sent first on one thread with two addresses: the second record was observed earlier.
        let rows = [seen(1, "m1", 50, 1), seen(2, "m0", 10, 2)];
        assert_eq!(sticky_mask(&rows, None), MaskDecision::Conflict { pinned: mask(1), requested: mask(2) });
        assert_eq!(sticky_mask(&rows, Some(mask(1))), MaskDecision::Keep(mask(1)));
        // At an equal moment the message id orders the evidence.
        let tie = [seen(1, "b", 10, 1), seen(2, "a", 10, 2)];
        assert_eq!(sticky_mask(&tie, None), MaskDecision::Conflict { pinned: mask(1), requested: mask(2) });
    }

    #[test]
    fn a_replayed_passport_is_the_same_row() {
        let rows = [seen(1, "m1", 10, 1)];
        assert!(!passport_is_new(&rows, &1, "m1"));
        assert!(passport_is_new(&rows, &2, "m1"));
        assert!(passport_is_new(&rows, &1, "m2"));
        // Duplicates of one address and message id read as one, the earliest observed.
        let dup = [seen(1, "m1", 30, 1), seen(1, "m1", 20, 2), seen(2, "m1", 40, 3)];
        let logical = logical_passports(&dup);
        assert_eq!(logical.len(), 2);
        assert_eq!(logical[0].recorded, 2);
    }

    #[test]
    fn a_message_id_loses_its_brackets_and_keeps_its_bounds() {
        assert_eq!(normalize_message_id("  <a.b@example.com>\t"), Ok("a.b@example.com".to_owned()));
        assert_eq!(normalize_message_id("<>"), Err(PassportKeyRefusal::MessageIdEmpty));
        assert_eq!(normalize_message_id(&"a".repeat(999)), Err(PassportKeyRefusal::MessageIdOver998Bytes));
        assert!(normalize_message_id(&"a".repeat(998)).is_ok());
        assert_eq!(normalize_message_id("a b"), Err(PassportKeyRefusal::MessageIdControlOrSpace));
        assert_eq!(normalize_message_id("<<a>>"), Err(PassportKeyRefusal::MessageIdBracket));
        assert_eq!(check_thread_key(""), Err(PassportKeyRefusal::ThreadEmpty));
        assert_eq!(check_thread_key(&"t".repeat(513)), Err(PassportKeyRefusal::ThreadOver512Bytes));
        assert_eq!(check_thread_key("t\u{7}"), Err(PassportKeyRefusal::ThreadControlOrSpace));
        assert_eq!(check_thread_key("thread-1"), Ok(()));
    }
}
