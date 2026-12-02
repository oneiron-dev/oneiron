// PORTED FROM crates/oneiron/src/reaction/write.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/chain.rs @ fc850abbb26
//! The chain of a turn, a reactor and a mark: a put and a take-back are entries of it, read oldest first.
//! Values in, a verdict out: the body reads the entries and writes the one this module asks for.

use crate::forms::{ReactionEntry, Reactor};
use core_pack_api::rows::scope::Moment;
use std::collections::BTreeMap;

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

/// The id a platform gave for each put MADE HERE, by the put's place in the entries of its turn: from the answer
/// of its send, or from its first echo. One put has one id: the form holds no second.
pub type BoundIds = BTreeMap<usize, String>;

/// The platform's id that names the entry at `place`: a mirrored entry's own origin, or the id a put made here
/// was bound to.
pub fn id_of<'a>(entries: &'a [ReactionEntry], bound: &'a BoundIds, place: usize) -> Option<&'a str> {
    entries.get(place)?.origin.as_deref().or_else(|| bound.get(&place).map(String::as_str))
}

/// The puts that STAND in every chain of one turn: per reactor and mark, the places in `entries` of the puts no
/// later entry took back, oldest first. The one rule of which put is live, for the write, the pills and the mirror:
/// - a put made here stands beside the puts that stand (two machines that were apart can each have put the mark);
/// - a mirrored add takes the place of the newest put that stands (a platform holds one add for a reactor and a
///   mark, so its newer add means the older one is gone there);
/// - a take-back made here takes back EVERY put that stands, so none survives it;
/// - a platform's removal takes back the one put its id names, and no other.
/// Old `reaction/chain.rs`, `StoredReaction::live`; `reaction/write.rs`, `Vault::remove_reaction` ("offline peers
/// can each have put the same reaction; the remove retracts every live claim of the tuple"); `reaction/mirror.rs`,
/// the provider's add and its removal.
// WAITS[CHAN-R3]: with the reaction as a claim each put is one claim with its own end; this is that rule over entries.
pub fn standing_puts<'a>(entries: &'a [ReactionEntry], bound: &BoundIds) -> BTreeMap<(&'a Reactor, &'a str), Vec<usize>> {
    let mut standing: BTreeMap<(&Reactor, &str), Vec<usize>> = BTreeMap::new();
    for (place, entry) in entries.iter().enumerate() {
        let puts = standing.entry((&entry.by, entry.mark.as_str())).or_default();
        match (entry.put, entry.origin.as_deref()) {
            (true, None) => puts.push(place),
            (true, Some(_)) => {
                puts.pop();
                puts.push(place);
            }
            (false, None) => puts.clear(),
            (false, Some(id)) => puts.retain(|&put| id_of(entries, bound, put) != Some(id)),
        }
    }
    standing
}

/// The puts that stand in one chain: what a take-back made here takes back, each of them, and what is taken off
/// the platform for each (the platform pack says what it can undo).
pub fn standing_in(entries: &[ReactionEntry], bound: &BoundIds, by: &Reactor, mark: &str) -> Vec<usize> {
    standing_puts(entries, bound).remove(&(by, mark)).unwrap_or_default()
}

/// What a request does to a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainMove {
    /// Write a new entry that puts the mark.
    Put,
    /// Write a new entry that takes back every put that stands ([`standing_in`] names each).
    TakeBack,
    /// Write nothing: the chain already stands as asked.
    Replayed,
}

/// A take-back of a chain with no entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoReactionToRemove;

/// What a put asks of its chain: `Replayed` while a put stands (a repeat put writes nothing), else `Put` (a put
/// after a take-back is a new entry of the same chain; taken-back entries never count against a new one).
/// Old `reaction/write.rs`, `Vault::react`.
pub fn put_move(standing: &[usize]) -> ChainMove {
    if standing.is_empty() { ChainMove::Put } else { ChainMove::Replayed }
}

/// What a take-back asks of its chain: `TakeBack` while a put stands; `Replayed` when none does; a chain with no
/// entry is refused.
/// Old `reaction/write.rs`, `Vault::remove_reaction`.
pub fn take_back_move(chain: &[&ReactionEntry], standing: &[usize]) -> Result<ChainMove, NoReactionToRemove> {
    match (chain.is_empty(), standing.is_empty()) {
        (true, _) => Err(NoReactionToRemove),
        (false, false) => Ok(ChainMove::TakeBack),
        (false, true) => Ok(ChainMove::Replayed),
    }
}

/// What the body read about a put made here before it writes: each a fact of the turn and of the reactor as the
/// act's own view gives it, never a word of the input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PutFacts {
    /// The reactor is the act's own proved actor (old: "reactor is not the write actor").
    pub reactor_is_the_actor: bool,
    /// The turn stands in a room: shown, not archived (old `target_room_in`).
    pub turn_is_live: bool,
    /// The reactor may write in the turn's room at the act's moment (old `require_reactor_in`).
    pub may_write_in_the_room: bool,
    /// The reactor could read the turn and was in its room AT THE REACTION'S OWN TIME (old
    /// `write_reaction_in_txn`: "one audience rule governs writes and reads").
    pub read_the_turn_at_its_occurrence: bool,
    /// The entry waits for its Owner's confirmation.
    pub awaits_confirmation: bool,
}

/// Why a put made here is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PutFault {
    NotTheActor,
    NoLiveTurn,
    /// The reactor may not write in the room now, or could not read the turn at the reaction's own time.
    Denied,
    Occurrence(OccurrenceFault),
}

/// What a put made here asks: the entry to write, and whether the mark goes to the platform now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PutVerdict {
    pub chain: ChainMove,
    /// False for a repeat, and for an entry that waits for its Owner's confirmation: it is HELD, not mirrored, and
    /// the confirmation sends it (old `Vault::react` and `release_cleared_reaction_in_txn`).
    pub mirror: bool,
}

/// A put made here, judged in the old order: the reactor is the actor; the turn is live; the reactor may write in
/// its room; the reaction's time is current; a repeat writes nothing; the reactor read the turn at the reaction's
/// own time; only a confirmed entry is mirrored.
/// Old `reaction/write.rs`, `Vault::react` and `write_reaction_in_txn`.
// WAITS[CHAN-R3]: no verb writes a reaction's entry yet; the body that will hands these facts in from its view.
pub fn judge_put(standing: &[usize], facts: PutFacts, occurred_at: Moment, at: Moment, skew_ms: u64) -> Result<PutVerdict, PutFault> {
    if !facts.reactor_is_the_actor {
        return Err(PutFault::NotTheActor);
    }
    if !facts.turn_is_live {
        return Err(PutFault::NoLiveTurn);
    }
    if !facts.may_write_in_the_room {
        return Err(PutFault::Denied);
    }
    check_occurrence(occurred_at, at, skew_ms, true).map_err(PutFault::Occurrence)?;
    if put_move(standing) == ChainMove::Replayed {
        return Ok(PutVerdict { chain: ChainMove::Replayed, mirror: false });
    }
    if !facts.read_the_turn_at_its_occurrence {
        return Err(PutFault::Denied);
    }
    Ok(PutVerdict { chain: ChainMove::Put, mirror: !facts.awaits_confirmation })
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

    /// The moves of a chain at the entries given, with no id bound.
    fn moves(entries: &[ReactionEntry], by: &str) -> (ChainMove, Result<ChainMove, NoReactionToRemove>) {
        let standing = standing_in(entries, &BoundIds::new(), &reactor(by), "👍");
        (put_move(&standing), take_back_move(&chain_of(entries, &reactor(by), "👍"), &standing))
    }

    /// A chain is one reactor's entries of one mark, in the order given; a repeat put and a repeat take-back
    /// write nothing; a take-back of nothing is refused; a put after a take-back is a new entry.
    #[test]
    fn a_chain_replays_its_repeats_and_refuses_a_take_back_of_nothing() {
        let entries = [entry("a", "👍", true), entry("b", "👍", true), entry("a", "🎉", true), entry("a", "👍", false)];
        assert_eq!(chain_of(&entries, &reactor("a"), "👍"), vec![&entries[0], &entries[3]]);
        assert_eq!(moves(&entries, "a"), (ChainMove::Put, Ok(ChainMove::Replayed)));
        assert_eq!(moves(&[], "a"), (ChainMove::Put, Err(NoReactionToRemove)));
        assert_eq!(moves(&entries, "b"), (ChainMove::Replayed, Ok(ChainMove::TakeBack)));
    }

    /// Old `Vault::remove_reaction`: two machines that were apart each put the same mark for one reactor. Both
    /// puts stand; ONE take-back names both (each is taken off the platform), and none survives it.
    #[test]
    fn a_take_back_takes_back_every_put_of_the_chain_that_stands() {
        let mut entries = vec![entry("a", "👍", true), entry("b", "👍", true), entry("a", "👍", true)];
        assert_eq!(standing_in(&entries, &BoundIds::new(), &reactor("a"), "👍"), vec![0, 2], "both peers' puts stand");
        assert_eq!(moves(&entries, "a"), (ChainMove::Replayed, Ok(ChainMove::TakeBack)));
        entries.push(entry("a", "👍", false));
        assert_eq!(standing_in(&entries, &BoundIds::new(), &reactor("a"), "👍"), Vec::<usize>::new());
        assert_eq!(standing_in(&entries, &BoundIds::new(), &reactor("b"), "👍"), vec![1], "another reactor's put is not touched");
        assert_eq!(moves(&entries, "a"), (ChainMove::Put, Ok(ChainMove::Replayed)));
    }

    /// A mirrored add takes the place of the newest put that stands; a platform's removal takes back the one put
    /// its id names (by its origin, or by the id a put made here was bound to) and leaves a peer's put standing.
    #[test]
    fn a_platforms_removal_takes_back_the_one_put_its_id_names() {
        let mirrored = |put: bool, id: &str| ReactionEntry { origin: Some(id.to_owned()), ..entry("a", "👍", put) };
        let entries = [entry("a", "👍", true), entry("a", "👍", true), mirrored(false, "s1")];
        let bound = BoundIds::from([(0, "s1".to_owned()), (1, "s2".to_owned())]);
        assert_eq!(standing_in(&entries, &bound, &reactor("a"), "👍"), vec![1], "the put bound to s1 is taken back, its peer stands");
        let superseded = [mirrored(true, "x1"), mirrored(true, "x2"), mirrored(false, "x1")];
        assert_eq!(standing_in(&superseded, &BoundIds::new(), &reactor("a"), "👍"), vec![1], "x2 took x1's place before x1's removal came");
        let removed = [mirrored(true, "x1"), mirrored(true, "x2"), mirrored(false, "x2")];
        assert_eq!(standing_in(&removed, &BoundIds::new(), &reactor("a"), "👍"), Vec::<usize>::new());
    }

    /// Old `Vault::react`, in its order: the reactor is the actor; the turn is live; the reactor may write in the
    /// room; the time is current; a repeat writes nothing and is not judged again; a reactor who could not read
    /// the turn AT THE REACTION'S OWN TIME is denied; an entry that waits for its confirmation is not mirrored.
    #[test]
    fn a_put_is_guarded_at_its_occurrence_and_an_unconfirmed_one_is_not_mirrored() {
        let fine = PutFacts { reactor_is_the_actor: true, turn_is_live: true, may_write_in_the_room: true, read_the_turn_at_its_occurrence: true, awaits_confirmation: false };
        let judge = |standing: &[usize], facts: PutFacts, occurred_at: u64| judge_put(standing, facts, Moment(occurred_at), Moment(1_000_000), 300_000);
        assert_eq!(judge(&[], fine, 1_000_000), Ok(PutVerdict { chain: ChainMove::Put, mirror: true }));
        assert_eq!(judge(&[], PutFacts { awaits_confirmation: true, ..fine }, 1_000_000), Ok(PutVerdict { chain: ChainMove::Put, mirror: false }));
        assert_eq!(judge(&[], PutFacts { read_the_turn_at_its_occurrence: false, ..fine }, 1_000_000), Err(PutFault::Denied));
        assert_eq!(judge(&[0], PutFacts { read_the_turn_at_its_occurrence: false, ..fine }, 1_000_000), Ok(PutVerdict { chain: ChainMove::Replayed, mirror: false }));
        assert_eq!(judge(&[], fine, 699_999), Err(PutFault::Occurrence(OccurrenceFault::NotCurrent)));
        // The order of the refusals.
        let nothing = PutFacts { reactor_is_the_actor: false, turn_is_live: false, may_write_in_the_room: false, read_the_turn_at_its_occurrence: false, awaits_confirmation: true };
        assert_eq!(judge(&[], nothing, 0), Err(PutFault::NotTheActor));
        assert_eq!(judge(&[], PutFacts { reactor_is_the_actor: true, ..nothing }, 0), Err(PutFault::NoLiveTurn));
        assert_eq!(judge(&[], PutFacts { reactor_is_the_actor: true, turn_is_live: true, ..nothing }, 0), Err(PutFault::Denied));
        assert_eq!(judge(&[], PutFacts { read_the_turn_at_its_occurrence: false, ..fine }, 0), Err(PutFault::Occurrence(OccurrenceFault::NotCurrent)), "the time is judged before the read at it");
    }

    proptest! {
        /// Whatever the history, writing what a move asks for leaves the chain as asked, and asking again writes
        /// nothing: a put and a take-back are idempotent, and taken-back entries never count against a new put.
        #[test]
        fn a_move_written_then_asked_again_is_replayed(history in proptest::collection::vec(any::<bool>(), 0..12), put in any::<bool>()) {
            let mut entries: Vec<ReactionEntry> = history.iter().map(|&p| entry("a", "👍", p)).collect();
            let (put_asks, take_back_asks) = moves(&entries, "a");
            match if put { Ok(put_asks) } else { take_back_asks } {
                Err(NoReactionToRemove) => prop_assert!(history.is_empty() && !put),
                Ok(ChainMove::Replayed) => prop_assert_eq!(history.last().copied().unwrap_or(false), put),
                Ok(ChainMove::Put) | Ok(ChainMove::TakeBack) => {
                    entries.push(entry("a", "👍", put));
                    let (put_again, take_back_again) = moves(&entries, "a");
                    prop_assert_eq!(if put { put_again } else { take_back_again.unwrap() }, ChainMove::Replayed);
                }
            }
        }
    }
}
