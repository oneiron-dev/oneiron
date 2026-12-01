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

/// What one mirrored fact asks of every entry on its turn (oldest first). `sent_from_here` holds the service's
/// ids of the reactions this vault sent to the platform for this turn: a fact that carries one of them is the
/// echo of an entry that already stands.
/// Old `reaction/mirror.rs`, `Vault::ingest_reaction` with `named_in` and `bind_echo_in_txn`.
pub fn mirror_move(entries: &[ReactionEntry], sent_from_here: &[String], fact: &MirroredReaction) -> Result<MirrorMove, MirrorFault> {
    let id = fact.reaction_id.as_str();
    let chain = chain_of(entries, &fact.by, &fact.mark);
    let names_this_id = |entry: &&ReactionEntry| entry.origin.as_deref() == Some(id);
    // The echo of a reaction sent from here: its chain must hold an entry made here (old: "echo differs from its
    // original reaction"), checked before the id is looked up, as the old echo door did.
    let echo = sent_from_here.iter().any(|sent| sent == id);
    if echo && !chain.iter().any(|entry| entry.origin.is_none()) {
        return Err(MirrorFault::EchoDiffers);
    }
    // An id names one reaction: an entry of another reactor or mark that carries it is refused (old: "provider
    // generation names another reaction").
    if entries.iter().filter(names_this_id).any(|entry| entry.by != fact.by || entry.mark != fact.mark) {
        return Err(MirrorFault::NamesAnotherReaction);
    }
    let last_named = chain.iter().rposition(names_this_id);
    match (fact.taken_back, echo) {
        // An echo of an add binds to the entry that stands: nothing is written.
        (false, true) => Ok(MirrorMove::Known),
        // A replayed add of a known id writes nothing; a new id is a new entry of the chain (a re-add carries a
        // new id). A put on a live chain supersedes its newest put, as the old retract-then-write did.
        (false, false) => Ok(if last_named.is_some() { MirrorMove::Known } else { MirrorMove::Put }),
        // A removal on the platform of a reaction sent from here takes the chain back while it stands, once.
        (true, true) => Ok(match last_named {
            Some(_) => MirrorMove::Known,
            None if is_live(&chain) => MirrorMove::TakeBack,
            None => MirrorMove::Known,
        }),
        // A removal takes back the add its id names while that add is the chain's newest entry; once taken back
        // or superseded it is known. An id no entry carries is refused (old: "not yet materialized").
        (true, false) => match last_named {
            None => Err(MirrorFault::NothingToRemove),
            Some(at) if at + 1 == chain.len() && chain[at].put => Ok(MirrorMove::TakeBack),
            Some(_) => Ok(MirrorMove::Known),
        },
    }
}

/// [`mirror_move`] with the platform's own time of an add, which keeps one more rule of the old file: a platform
/// holds one add per reactor and mark, so an add OLDER than the chain's live put is stale and writes nothing.
/// Beside the committed signature because [`MirroredReaction`] carries no time.
/// Old `reaction/mirror.rs`, `ProviderAdd`: `*occurred_at < live.value.occurred_at`.
pub fn mirror_move_at(entries: &[ReactionEntry], sent_from_here: &[String], fact: &MirroredReaction, occurred_at: Moment) -> Result<MirrorMove, MirrorFault> {
    let verdict = mirror_move(entries, sent_from_here, fact)?;
    if verdict == MirrorMove::Put {
        let chain = chain_of(entries, &fact.by, &fact.mark);
        if is_live(&chain) && chain.last().is_some_and(|live| occurred_at < live.occurred_at) {
            return Ok(MirrorMove::Known);
        }
    }
    Ok(verdict)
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

    fn fact(by: &str, mark: &str, id: &str, taken_back: bool) -> MirroredReaction {
        MirroredReaction { by: reactor(by), mark: mark.to_owned(), reaction_id: id.to_owned(), taken_back }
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

    /// The echo of a reaction sent from here writes nothing, and must be of a chain that holds an entry made
    /// here; a removal of it on the platform takes the chain back once.
    #[test]
    fn an_echo_binds_to_the_reaction_sent_from_here() {
        let sent = ["s1".to_owned()];
        let mut entries = vec![entry("a", "👍", true, None, 1)];
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", false)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "🎉", "s1", false)), Err(MirrorFault::EchoDiffers));
        assert_eq!(mirror_move(&entries, &sent, &fact("b", "👍", "s1", false)), Err(MirrorFault::EchoDiffers));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::TakeBack));
        entries.push(entry("a", "👍", false, Some("s1"), 2));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::Known));
    }

    /// The old stale rule, kept beside: an add older than the live put writes nothing; a newer one supersedes it.
    #[test]
    fn an_add_older_than_the_live_put_is_stale() {
        let entries = [entry("a", "👍", true, Some("x1"), 100)];
        assert_eq!(mirror_move_at(&entries, &[], &fact("a", "👍", "x0", false), Moment(99)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move_at(&entries, &[], &fact("a", "👍", "x2", false), Moment(100)), Ok(MirrorMove::Put));
        assert_eq!(mirror_move_at(&[], &[], &fact("a", "👍", "x2", false), Moment(0)), Ok(MirrorMove::Put));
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
