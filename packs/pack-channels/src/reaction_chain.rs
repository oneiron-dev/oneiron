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
    // The count stops one past the bound, so a long text is never walked whole.
    match mark.chars().take(MAX_MARK_SCALARS + 1).count() {
        0 => Err(MarkFault::Empty),
        n if n > MAX_MARK_SCALARS => Err(MarkFault::TooLong),
        _ if mark.chars().any(char::is_control) => Err(MarkFault::ControlCharacter),
        _ => Ok(()),
    }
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
    // The old order: the future first, then the backdated first-party reaction.
    if occurred_at.0 > at.0.saturating_add(skew_ms) {
        return Err(OccurrenceFault::InTheFuture);
    }
    if first_party && occurred_at.0 < at.0.saturating_sub(skew_ms) {
        return Err(OccurrenceFault::NotCurrent);
    }
    Ok(())
}

/// The entries of one chain (a reactor and a mark) out of every entry on one turn, in the order given (oldest
/// first).
/// Old `reaction/chain.rs`, `chain_in`.
pub fn chain_of<'a>(entries: &'a [ReactionEntry], by: &Reactor, mark: &str) -> Vec<&'a ReactionEntry> {
    entries.iter().filter(|entry| &entry.by == by && entry.mark == mark).collect()
}

/// True while the chain's newest entry is a put.
/// Old `reaction/chain.rs`, `StoredReaction::live`, read over the chain.
pub fn is_live(chain: &[&ReactionEntry]) -> bool {
    chain.last().is_some_and(|entry| entry.put)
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
    if is_live(chain) { ChainMove::Replayed } else { ChainMove::Put }
}

/// What a take-back asks of its chain: `TakeBack` on a live chain; `Replayed` when its newest entry is a
/// take-back; a chain with no entry is refused.
/// Old `reaction/write.rs`, `Vault::remove_reaction`.
pub fn take_back_move(chain: &[&ReactionEntry]) -> Result<ChainMove, NoReactionToRemove> {
    match chain.last() {
        None => Err(NoReactionToRemove),
        Some(entry) if entry.put => Ok(ChainMove::TakeBack),
        Some(_) => Ok(ChainMove::Replayed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::store::RowKey;
    use proptest::prelude::*;

    fn reactor(address: &str) -> Reactor {
        Reactor::Outside { platform: Name::new("channels.test_platform"), address: address.to_owned() }
    }

    fn entry(by: &str, mark: &str, put: bool) -> ReactionEntry {
        ReactionEntry {
            turn: RowKey::new(Name::new("notes.note"), b"turn-1".to_vec()),
            by: reactor(by),
            mark: mark.to_owned(),
            put,
            occurred_at: Moment(1_000),
            origin: None,
        }
    }

    /// The bound of a mark counts scalars, not bytes; an empty mark, one over the bound and one with a control
    /// character are refused, in that order.
    #[test]
    fn a_mark_is_one_to_sixty_four_printable_scalars() {
        assert_eq!(check_mark(""), Err(MarkFault::Empty));
        assert_eq!(check_mark(&"👍".repeat(MAX_MARK_SCALARS)), Ok(()));
        assert_eq!(check_mark(&"a".repeat(MAX_MARK_SCALARS + 1)), Err(MarkFault::TooLong));
        assert_eq!(check_mark(&format!("{}\n", "a".repeat(MAX_MARK_SCALARS))), Err(MarkFault::TooLong));
        assert_eq!(check_mark("ok\u{7}"), Err(MarkFault::ControlCharacter));
    }

    /// The skew is inclusive at both ends; only a reaction made here is held to the lower end; the future is
    /// judged first; neither end overflows.
    #[test]
    fn a_reaction_time_is_held_to_the_skew_and_a_first_party_one_to_both_ends() {
        let at = Moment(1_000_000);
        let skew = 300_000;
        assert_eq!(check_occurrence(Moment(1_300_000), at, skew, true), Ok(()));
        assert_eq!(check_occurrence(Moment(1_300_001), at, skew, false), Err(OccurrenceFault::InTheFuture));
        assert_eq!(check_occurrence(Moment(1_300_001), at, skew, true), Err(OccurrenceFault::InTheFuture));
        assert_eq!(check_occurrence(Moment(700_000), at, skew, true), Ok(()));
        assert_eq!(check_occurrence(Moment(699_999), at, skew, true), Err(OccurrenceFault::NotCurrent));
        assert_eq!(check_occurrence(Moment(0), at, skew, false), Ok(()), "a mirrored reaction may be old");
        assert_eq!(check_occurrence(Moment(u64::MAX), Moment(u64::MAX - 1), skew, true), Ok(()));
        assert_eq!(check_occurrence(Moment(0), Moment(10), skew, true), Ok(()));
    }

    /// A chain is one reactor's entries of one mark, in the order given; a repeat put and a repeat take-back
    /// write nothing; a take-back of nothing is refused; a put after a take-back is a new entry.
    #[test]
    fn a_chain_replays_its_repeats_and_refuses_a_take_back_of_nothing() {
        let entries = [entry("a", "👍", true), entry("b", "👍", true), entry("a", "🎉", true), entry("a", "👍", false)];
        let chain = chain_of(&entries, &reactor("a"), "👍");
        assert_eq!(chain, vec![&entries[0], &entries[3]]);
        assert!(!is_live(&chain));
        assert_eq!(put_move(&chain), ChainMove::Put);
        assert_eq!(take_back_move(&chain), Ok(ChainMove::Replayed));
        assert_eq!(take_back_move(&[]), Err(NoReactionToRemove));
        assert_eq!(put_move(&[]), ChainMove::Put);
        let live = chain_of(&entries, &reactor("b"), "👍");
        assert_eq!((put_move(&live), take_back_move(&live)), (ChainMove::Replayed, Ok(ChainMove::TakeBack)));
    }

    proptest! {
        /// Whatever the history, writing what a move asks for leaves the chain as asked, and asking again writes
        /// nothing: a put and a take-back are idempotent, and taken-back entries never count against a new put.
        #[test]
        fn a_move_written_then_asked_again_is_replayed(history in proptest::collection::vec(any::<bool>(), 0..12), put in any::<bool>()) {
            let mut entries: Vec<ReactionEntry> = history.iter().map(|&p| entry("a", "👍", p)).collect();
            let asked = {
                let chain = chain_of(&entries, &reactor("a"), "👍");
                if put { Ok(put_move(&chain)) } else { take_back_move(&chain) }
            };
            match asked {
                Err(NoReactionToRemove) => prop_assert!(history.is_empty() && !put),
                Ok(ChainMove::Replayed) => prop_assert_eq!(is_live(&chain_of(&entries, &reactor("a"), "👍")), put),
                Ok(ChainMove::Put) | Ok(ChainMove::TakeBack) => {
                    entries.push(entry("a", "👍", put));
                    let chain = chain_of(&entries, &reactor("a"), "👍");
                    prop_assert_eq!(is_live(&chain), put);
                    let again = if put { put_move(&chain) } else { take_back_move(&chain).unwrap() };
                    prop_assert_eq!(again, ChainMove::Replayed);
                }
            }
        }
    }
}
