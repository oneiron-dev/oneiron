// PORTED FROM crates/oneiron/src/reaction/mirror.rs @ fc850abbb26
//! A reaction mirrored from a platform: it lands once by the platform's own id of the add, and a removal takes
//! back that entry and no other. Values in, a verdict out.

use crate::forms::{ReactionEntry, Reactor};
use crate::reaction_chain::{chain_of, is_live};
use core_pack_api::rows::scope::Moment;

/// One reaction fact a platform reported, already bound to its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirroredReaction {
    pub by: Reactor,
    pub mark: String,
    /// The platform's own id of the add: an add carries its own, a removal names the add it removes.
    pub reaction_id: String,
    pub taken_back: bool,
    /// The platform's own time of the fact (`EventIn::at`).
    pub occurred_at: Moment,
}

/// What a mirrored fact asks of the entries on its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorMove {
    /// Write a new entry that puts the mark, with this fact's id as its origin.
    Put,
    /// Write a new entry that takes back the put whose origin is this fact's id.
    TakeBack,
    /// Write nothing: the add landed before, the removal was applied before, or the fact is the echo of a
    /// reaction sent from here.
    Known,
}

/// Why a mirrored fact is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorFault {
    /// The platform's id names an entry of another reactor or another mark.
    NamesAnotherReaction,
    /// The echo's reactor or mark differs from the reaction sent from here.
    EchoDiffers,
    /// A removal that names no add this turn holds.
    NothingToRemove,
}

/// What one mirrored fact asks of every entry on its turn (oldest first). `sent_from_here` pairs the service's id
/// of each reaction this vault sent to the platform for this turn with the place in `entries` of the ONE entry it
/// was sent for: a fact that carries such an id is the echo of that entry, or the platform's removal of it.
/// Old `reaction/mirror.rs`, `Vault::ingest_reaction` with `named_in` and `bind_echo_in_txn`.
pub fn mirror_move(entries: &[ReactionEntry], sent_from_here: &[(String, usize)], fact: &MirroredReaction) -> Result<MirrorMove, MirrorFault> {
    let id = fact.reaction_id.as_str();
    let chain = chain_of(entries, &fact.by, &fact.mark);
    let names_this_id = |entry: &&ReactionEntry| entry.origin.as_deref() == Some(id);
    // The echo of a reaction sent from here names one entry, its original: a put made here, and an entry of the
    // fact's own chain (old: "echo differs from its original reaction"; an original that is itself mirrored is
    // "already bound to a provider generation"). Its place in the chain is kept.
    let original = match sent_from_here.iter().find(|(sent, _)| sent == id) {
        None => None,
        Some((_, at)) => {
            let entry = entries.get(*at).filter(|entry| entry.put && entry.origin.is_none()).ok_or(MirrorFault::EchoDiffers)?;
            Some(chain.iter().position(|of_chain| std::ptr::eq(*of_chain, entry)).ok_or(MirrorFault::EchoDiffers)?)
        }
    };
    // An id names one reaction: an entry of another reactor or mark that carries it is refused, and so is a
    // mirrored add under the id of a reaction sent from here (old: "provider generation names another reaction").
    let of_another = entries.iter().filter(names_this_id).any(|entry| entry.by != fact.by || entry.mark != fact.mark);
    if of_another || (original.is_some() && chain.iter().any(|entry| names_this_id(entry) && entry.put)) {
        return Err(MirrorFault::NamesAnotherReaction);
    }
    let last_named = chain.iter().rposition(names_this_id);
    match (fact.taken_back, original) {
        // An echo of an add binds to the entry that stands: nothing is written.
        (false, Some(_)) => Ok(MirrorMove::Known),
        // A replayed add of a known id writes nothing; a new id is a new entry of the chain (a re-add carries a
        // new id). A put on a live chain supersedes its newest put, as the old retract-then-write did. A platform
        // holds one add per reactor and mark, so an add OLDER than the chain's live put is stale and writes
        // nothing (old `ProviderAdd`: `*occurred_at < live.value.occurred_at`).
        (false, None) => {
            let stale = is_live(&chain) && chain.last().is_some_and(|live| fact.occurred_at < live.occurred_at);
            Ok(if last_named.is_some() || stale { MirrorMove::Known } else { MirrorMove::Put })
        }
        // A removal on the platform of a reaction sent from here takes back THAT put, while it is the chain's
        // newest entry. Once it was taken back, here or there, the removal is known; and when the mark was put
        // again since, the newer put stands (old: the row the id names is no longer live: replayed).
        (true, Some(at)) => Ok(if at + 1 == chain.len() { MirrorMove::TakeBack } else { MirrorMove::Known }),
        // A removal takes back the add its id names while that add is the chain's newest entry; once taken back
        // or superseded it is known. An id no entry carries is refused (old: "not yet materialized").
        (true, None) => match last_named {
            None => Err(MirrorFault::NothingToRemove),
            Some(at) if at + 1 == chain.len() && chain[at].put => Ok(MirrorMove::TakeBack),
            Some(_) => Ok(MirrorMove::Known),
        },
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

    fn entry(by: &str, mark: &str, put: bool, origin: Option<&str>, at: u64) -> ReactionEntry {
        ReactionEntry {
            turn: RowKey::new(Name::new("notes.note"), b"turn-1".to_vec()),
            by: reactor(by),
            mark: mark.to_owned(),
            put,
            occurred_at: Moment(at),
            origin: origin.map(str::to_owned),
        }
    }

    /// A fact dated later than every entry of the tests, so that only the tests of a stale add meet that rule.
    fn fact(by: &str, mark: &str, id: &str, taken_back: bool) -> MirroredReaction {
        fact_at(by, mark, id, taken_back, u64::MAX)
    }

    fn fact_at(by: &str, mark: &str, id: &str, taken_back: bool, at: u64) -> MirroredReaction {
        MirroredReaction { by: reactor(by), mark: mark.to_owned(), reaction_id: id.to_owned(), taken_back, occurred_at: Moment(at) }
    }

    /// An add lands once by its id; a re-add with a new id is a new entry; a removal takes back the add its id
    /// names and no other; a removal of an id no entry carries is refused.
    #[test]
    fn an_add_lands_once_and_a_removal_takes_back_only_the_add_it_names() {
        let mut entries = Vec::new();
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x1", false)), Ok(MirrorMove::Put));
        entries.push(entry("a", "👍", true, Some("x1"), 1));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x1", false)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x9", true)), Err(MirrorFault::NothingToRemove));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x1", true)), Ok(MirrorMove::TakeBack));
        entries.push(entry("a", "👍", false, Some("x1"), 2));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x1", true)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x2", false)), Ok(MirrorMove::Put));
        entries.push(entry("a", "👍", true, Some("x2"), 3));
        entries.push(entry("a", "👍", true, Some("x3"), 4));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x2", true)), Ok(MirrorMove::Known), "a superseded add");
        assert_eq!(mirror_move(&entries, &[], &fact("a", "👍", "x3", true)), Ok(MirrorMove::TakeBack));
    }

    /// An id names one reaction: a fact of another reactor or mark that carries it is refused.
    #[test]
    fn an_id_of_another_reactor_or_mark_is_refused() {
        let entries = [entry("a", "👍", true, Some("x1"), 1)];
        assert_eq!(mirror_move(&entries, &[], &fact("b", "👍", "x1", false)), Err(MirrorFault::NamesAnotherReaction));
        assert_eq!(mirror_move(&entries, &[], &fact("a", "🎉", "x1", true)), Err(MirrorFault::NamesAnotherReaction));
    }

    /// The echo of a reaction sent from here writes nothing and is checked against the one entry it was sent
    /// for; a removal of it on the platform takes that entry back once.
    #[test]
    fn an_echo_binds_to_the_reaction_sent_from_here() {
        let sent = [("s1".to_owned(), 0)];
        let mut entries = vec![entry("a", "👍", true, None, 1)];
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", false)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "🎉", "s1", false)), Err(MirrorFault::EchoDiffers));
        assert_eq!(mirror_move(&entries, &sent, &fact("b", "👍", "s1", false)), Err(MirrorFault::EchoDiffers));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::TakeBack));
        entries.push(entry("a", "👍", false, Some("s1"), 2));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::Known));
    }

    /// An echo is checked against its ONE original, not against any entry made here: the id sent for one
    /// reactor's put is no echo of another reactor's put of the same mark, nor of an entry that is mirrored, a
    /// take-back or not there; and a mirrored add under the id of a sent reaction is another reaction.
    #[test]
    fn an_echo_is_checked_against_the_one_entry_it_was_sent_for() {
        let entries = [entry("a", "👍", true, None, 1), entry("b", "👍", true, None, 2), entry("a", "🎉", true, Some("x1"), 3), entry("b", "👍", false, None, 4)];
        let sent_for = |at: usize| [("s1".to_owned(), at)];
        assert_eq!(mirror_move(&entries, &sent_for(0), &fact("a", "👍", "s1", false)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &sent_for(0), &fact("b", "👍", "s1", false)), Err(MirrorFault::EchoDiffers), "b's chain holds an entry made here, but not the one s1 was sent for");
        assert_eq!(mirror_move(&entries, &sent_for(2), &fact("a", "🎉", "s1", false)), Err(MirrorFault::EchoDiffers), "a mirrored entry is no original");
        assert_eq!(mirror_move(&entries, &sent_for(3), &fact("b", "👍", "s1", false)), Err(MirrorFault::EchoDiffers), "a take-back is no original");
        assert_eq!(mirror_move(&entries, &sent_for(9), &fact("a", "👍", "s1", false)), Err(MirrorFault::EchoDiffers), "no such entry");
        let doubled = [entry("a", "👍", true, None, 1), entry("a", "👍", true, Some("s1"), 2)];
        assert_eq!(mirror_move(&doubled, &sent_for(0), &fact("a", "👍", "s1", false)), Err(MirrorFault::NamesAnotherReaction));
    }

    /// A platform's removal of an EARLIER sent reaction that arrives after the person took the mark back and put
    /// it again here takes back nothing: the newer put stands. The removal of the newer one takes it back.
    #[test]
    fn a_removal_of_an_earlier_sent_reaction_leaves_the_mark_that_was_put_again() {
        let entries = [entry("a", "👍", true, None, 1), entry("a", "👍", false, None, 2), entry("a", "👍", true, None, 3)];
        let sent = [("s1".to_owned(), 0), ("s2".to_owned(), 2)];
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::Known), "the earlier put was taken back here already");
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s2", true)), Ok(MirrorMove::TakeBack));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s2", false)), Ok(MirrorMove::Known), "and its echo writes nothing");
    }

    /// The old stale rule: an add older than the live put writes nothing; a newer one supersedes it.
    #[test]
    fn an_add_older_than_the_live_put_is_stale() {
        let entries = [entry("a", "👍", true, Some("x1"), 100)];
        assert_eq!(mirror_move(&entries, &[], &fact_at("a", "👍", "x0", false, 99)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &[], &fact_at("a", "👍", "x2", false, 100)), Ok(MirrorMove::Put));
        assert_eq!(mirror_move(&[], &[], &fact_at("a", "👍", "x2", false, 0)), Ok(MirrorMove::Put));
    }

    proptest! {
        /// Any history of adds and removals, each written as asked: a fact asked again writes nothing, so a
        /// platform that delivers a fact twice changes nothing the second time.
        #[test]
        fn a_mirrored_fact_written_then_delivered_again_is_known(
            facts in proptest::collection::vec((0u8..3, any::<bool>()), 0..12),
        ) {
            let mut entries: Vec<ReactionEntry> = Vec::new();
            for (n, (id, taken_back)) in facts.into_iter().enumerate() {
                let fact = fact("a", "👍", &format!("x{id}"), taken_back);
                match mirror_move(&entries, &[], &fact) {
                    Ok(MirrorMove::Put) | Ok(MirrorMove::TakeBack) => {
                        entries.push(entry("a", "👍", !taken_back, Some(&fact.reaction_id), n as u64));
                        prop_assert_eq!(mirror_move(&entries, &[], &fact), Ok(MirrorMove::Known));
                    }
                    Ok(MirrorMove::Known) => {}
                    Err(fault) => prop_assert_eq!(fault, MirrorFault::NothingToRemove),
                }
            }
        }
    }
}
