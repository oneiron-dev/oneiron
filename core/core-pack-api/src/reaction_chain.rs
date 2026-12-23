// PORTED FROM crates/oneiron/src/reaction/write.rs @ fc850abbb26
// PORTED FROM crates/oneiron/src/reaction/chain.rs @ fc850abbb26
//! The chain of a turn, a reactor and a mark: a put and a take-back are entries of it, read oldest first.
//! Values in, a verdict out: the body reads the entries and writes the one this module asks for.
//!
//! Shared by the packs that write or read a reaction, so there is ONE rule of which mark stands: `pack-talk` (the marks
//! of its room, put here) and `pack-channels` (the marks a platform mirrors). The rules' tests stand in `pack-channels`,
//! where the rules were ported to.

use core_base::Id;
use core_base::register::Name;
use core_rows::scope::Moment;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Who put a mark: a person of the vault, or somebody at a platform by their address there.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reactor {
    Person(Id),
    Outside { platform: Name, address: String },
}

/// One entry of the chain of a turn, a reactor and a mark: what one reaction's claim says (kind `talk.reaction`),
/// put here or mirrored from a platform.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReactionEntry {
    /// The row the mark is on: a turn, or one later message of it.
    pub turn: RowKey,
    pub by: Reactor,
    pub mark: String,
    /// True: this entry puts the mark. False: it takes the mark back.
    pub put: bool,
    /// The reaction's own time.
    pub occurred_at: Moment,
    /// For a mirrored reaction: the platform's own id of the add (a take-back names the add it removes).
    pub origin: Option<String>,
}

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
pub fn check_occurrence(
    occurred_at: Moment,
    at: Moment,
    skew_ms: u64,
    first_party: bool,
) -> Result<(), OccurrenceFault> {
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
pub fn chain_of<'a>(
    entries: &'a [ReactionEntry],
    by: &Reactor,
    mark: &str,
) -> Vec<&'a ReactionEntry> {
    entries
        .iter()
        .filter(|entry| &entry.by == by && entry.mark == mark)
        .collect()
}

/// The id a platform gave for each put MADE HERE, by the put's place in the entries of its turn: from the answer
/// of its send, or from its first echo. One put has one id: the form holds no second.
pub type BoundIds = BTreeMap<usize, String>;

/// The platform's id that names the entry at `place`: a mirrored entry's own origin, or the id a put made here
/// was bound to.
pub fn id_of<'a>(
    entries: &'a [ReactionEntry],
    bound: &'a BoundIds,
    place: usize,
) -> Option<&'a str> {
    entries
        .get(place)?
        .origin
        .as_deref()
        .or_else(|| bound.get(&place).map(String::as_str))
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
// Need CHAN-R3 is answered: every entry is a claim of its own, a take-back too, so two machines that were apart merge to
// one set of entries, and this rule over them says the same on both.
pub fn standing_puts<'a>(
    entries: &'a [ReactionEntry],
    bound: &BoundIds,
) -> BTreeMap<(&'a Reactor, &'a str), Vec<usize>> {
    let mut standing: BTreeMap<(&Reactor, &str), Vec<usize>> = BTreeMap::new();
    for (place, entry) in entries.iter().enumerate() {
        let puts = standing
            .entry((&entry.by, entry.mark.as_str()))
            .or_default();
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
pub fn standing_in(
    entries: &[ReactionEntry],
    bound: &BoundIds,
    by: &Reactor,
    mark: &str,
) -> Vec<usize> {
    standing_puts(entries, bound)
        .remove(&(by, mark))
        .unwrap_or_default()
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
    if standing.is_empty() {
        ChainMove::Put
    } else {
        ChainMove::Replayed
    }
}

/// What a take-back asks of its chain: `TakeBack` while a put stands; `Replayed` when none does; a chain with no
/// entry is refused.
/// Old `reaction/write.rs`, `Vault::remove_reaction`.
pub fn take_back_move(
    chain: &[&ReactionEntry],
    standing: &[usize],
) -> Result<ChainMove, NoReactionToRemove> {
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
// `talk.reaction.put` writes an entry made here; its body hands these facts in from its view.
pub fn judge_put(
    standing: &[usize],
    facts: PutFacts,
    occurred_at: Moment,
    at: Moment,
    skew_ms: u64,
) -> Result<PutVerdict, PutFault> {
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
        return Ok(PutVerdict {
            chain: ChainMove::Replayed,
            mirror: false,
        });
    }
    if !facts.read_the_turn_at_its_occurrence {
        return Err(PutFault::Denied);
    }
    Ok(PutVerdict {
        chain: ChainMove::Put,
        mirror: !facts.awaits_confirmation,
    })
}
