// PORTED FROM crates/oneiron/src/reaction/write.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/chain.rs @ fc850abbb26
//! The chain of a turn, a reactor and a mark: a put and a take-back are entries of it, read oldest first.
//! Values in, a verdict out: the body reads the entries and writes the one this module asks for.

use crate::forms::{ReactionEntry, Reactor};
use core_pack_api::rows::scope::Moment;

/// The most scalars a mark may have. A bound of the form, not a policy.
/// Old `crates/oneiron/src/claim/reaction_record.rs`, `MAX_GLYPH_SCALARS`.
pub const MAX_MARK_SCALARS: usize = 64;

/// Why a mark does not read as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkFault {
    Empty,
    /// More than [`MAX_MARK_SCALARS`] scalars.
    TooLong,
    ControlCharacter,
}

/// A mark is 1 to [`MAX_MARK_SCALARS`] printable scalars.
/// Old `claim/reaction_record.rs`, `validate_glyph`.
pub fn check_mark(mark: &str) -> Result<(), MarkFault> {
    let _ = mark;
    todo!("port of old claim/reaction_record.rs, validate_glyph")
}

/// Why a reaction's own time is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccurrenceFault {
    /// Later than the act's moment by more than the skew.
    InTheFuture,
    /// A reaction made here that is earlier than the act's moment by more than the skew: a backdated one could
    /// reach a reader whose window closed before it was made.
    NotCurrent,
}

/// A reaction's own time against the act's moment. `skew_ms` is `channels.reaction.clock_skew` in milliseconds.
/// Every reaction: not later than `at + skew_ms`. One made here (`first_party`): also not earlier than
/// `at - skew_ms`. Saturating at both ends.
/// Old `reaction/write.rs`, `require_occurrence` and `require_current_occurrence`.
pub fn check_occurrence(occurred_at: Moment, at: Moment, skew_ms: u64, first_party: bool) -> Result<(), OccurrenceFault> {
    let _ = (occurred_at, at, skew_ms, first_party);
    todo!("port of old reaction/write.rs, require_occurrence and require_current_occurrence")
}

/// The entries of one chain (a reactor and a mark) out of every entry on one turn, in the order given (oldest
/// first).
/// Old `reaction/chain.rs`, `chain_in`.
pub fn chain_of<'a>(entries: &'a [ReactionEntry], by: &Reactor, mark: &str) -> Vec<&'a ReactionEntry> {
    let _ = (entries, by, mark);
    todo!("port of old reaction/chain.rs, chain_in")
}

/// True while the chain's newest entry is a put.
/// Old `reaction/chain.rs`, `StoredReaction::live`, read over the chain.
pub fn is_live(chain: &[&ReactionEntry]) -> bool {
    let _ = chain;
    todo!("port of old reaction/chain.rs, StoredReaction::live")
}

/// What a request does to a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainMove {
    /// Write a new entry that puts the mark.
    Put,
    /// Write a new entry that takes the mark back.
    TakeBack,
    /// Write nothing: the chain already stands as asked.
    Replayed,
}

/// A take-back of a chain with no entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoReactionToRemove;

/// What a put asks of its chain: `Replayed` on a live chain (a repeat put writes nothing), else `Put` (a put after
/// a take-back is a new entry of the same chain; taken-back entries never count against a new one).
/// Old `reaction/write.rs`, `Vault::react`.
pub fn put_move(chain: &[&ReactionEntry]) -> ChainMove {
    let _ = chain;
    todo!("port of old reaction/write.rs, Vault::react")
}

/// What a take-back asks of its chain: `TakeBack` on a live chain; `Replayed` when its newest entry is a
/// take-back; a chain with no entry is refused.
/// Old `reaction/write.rs`, `Vault::remove_reaction`.
pub fn take_back_move(chain: &[&ReactionEntry]) -> Result<ChainMove, NoReactionToRemove> {
    let _ = chain;
    todo!("port of old reaction/write.rs, Vault::remove_reaction")
}
