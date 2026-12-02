// PORTED FROM crates/oneiron/src/reaction/mirror.rs @ fc850abbb26
//! A reaction mirrored from a platform: it lands once by the platform's own id of the add, and a removal takes
//! back that entry and no other. Values in, a verdict out.

use crate::forms::{ReactionEntry, Reactor};
use crate::reaction_chain::{BoundIds, standing_in};
use core_pack_api::base::register::Name;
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
    /// For an add that names the send it echoes: the place in the turn's entries of the put made here.
    /// Old `ReactionIngress::Echo::original`.
    pub echo_of: Option<usize>,
}

/// What a mirrored fact asks of the entries on its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorMove {
    /// Write a new entry that puts the mark, with this fact's id as its origin.
    Put,
    /// Write a new entry that takes back the one put this fact's id names, with that id as its origin.
    TakeBack,
    /// Write nothing: the add landed before, the removal was applied before, or the echo is bound already.
    Known,
    /// Write no entry, and SAVE this fact's id as the one id of the put made here at this place: it is the echo of
    /// that put, and a later removal finds the put by it.
    BindEcho { put: usize },
}

/// Why a mirrored fact is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MirrorFault {
    /// The platform's id names an entry of another reactor or another mark, or two puts.
    NamesAnotherReaction,
    /// The echo's reactor or mark differs from the reaction sent from here.
    EchoDiffers,
    /// A removal that names no add this turn holds.
    NothingToRemove,
    /// A second id for a put made here that is bound to one already, or an echo of an entry no send was made for.
    AlreadyBound,
    /// The turn's thread is bound to no platform, or to another than the one that reported the fact.
    OutsideItsPlatformsThread,
    /// The reactor may no longer write in the turn's room.
    Denied,
}

/// A mirrored fact lands only on a turn whose thread is bound to the platform that reported it, for a reactor who
/// may still write there. Asked before [`mirror_move`], in this order.
/// Old `reaction/mirror.rs`, `require_mirror_target`.
pub fn check_mirror_target(thread_bound_to: Option<&Name>, reported_by: &Name, reactor_may_write: bool) -> Result<(), MirrorFault> {
    if thread_bound_to != Some(reported_by) {
        return Err(MirrorFault::OutsideItsPlatformsThread);
    }
    if !reactor_may_write {
        return Err(MirrorFault::Denied);
    }
    Ok(())
}

/// What one mirrored fact asks of every entry on its turn (oldest first). `bound` holds, for each put made here,
/// the ONE id the platform gave for it (the answer of its send, or its first echo): a fact that carries such an id
/// is the echo of that put, or the platform's removal of it.
/// Old `reaction/mirror.rs`, `Vault::ingest_reaction` with `named_in` and `bind_echo_in_txn`.
// WAITS[CHAN-R3] and the landing (G24): no verb lands a mirrored reaction yet.
pub fn mirror_move(entries: &[ReactionEntry], bound: &BoundIds, fact: &MirroredReaction) -> Result<MirrorMove, MirrorFault> {
    let id = fact.reaction_id.as_str();
    let of_chain = |place: usize| entries.get(place).is_some_and(|entry| entry.by == fact.by && entry.mark == fact.mark);
    let made_here = |place: usize| entries.get(place).is_some_and(|entry| entry.put && entry.origin.is_none());
    let carries = |entry: &ReactionEntry| entry.origin.as_deref() == Some(id);
    // The put made here that the id is bound to: one put, made here, of the fact's own chain (old: "echo differs
    // from its original reaction").
    let mut bound_to = bound.iter().filter(|(_, of)| of.as_str() == id).map(|(&place, _)| place);
    let bound_put = bound_to.next();
    if bound_put.is_some_and(|place| !made_here(place) || !of_chain(place)) {
        return Err(MirrorFault::EchoDiffers);
    }
    // An id names one reaction: an entry of another reactor or mark that carries it is refused, and so are two
    // puts under one id (old: "provider generation names another reaction").
    let of_another = entries.iter().enumerate().any(|(place, entry)| carries(entry) && !of_chain(place));
    let mirrored_put = entries.iter().enumerate().rposition(|(place, entry)| carries(entry) && entry.put && of_chain(place));
    if of_another || bound_to.next().is_some() || (bound_put.is_some() && mirrored_put.is_some()) {
        return Err(MirrorFault::NamesAnotherReaction);
    }
    let named_put = bound_put.or(mirrored_put);
    let standing = standing_in(entries, bound, &fact.by, &fact.mark);
    if fact.taken_back {
        // A removal takes back the ONE put its id names while that put stands; once taken back, here or there, or
        // superseded, it is known. An id no put carries is refused (old: "not yet materialized").
        let put = named_put.ok_or(MirrorFault::NothingToRemove)?;
        return Ok(if standing.contains(&put) { MirrorMove::TakeBack } else { MirrorMove::Known });
    }
    if let Some(original) = fact.echo_of {
        // An echo that names its send: the put of this chain it was sent for. The id it carries is that put's one
        // id from now on; a put that has one, or an entry no send was made for, takes no second (old: "echo target
        // is already bound to a provider generation").
        if !of_chain(original) {
            return Err(MirrorFault::EchoDiffers);
        }
        return match named_put {
            Some(named) if named == original => Ok(MirrorMove::Known),
            Some(_) => Err(MirrorFault::NamesAnotherReaction),
            None if !made_here(original) || bound.contains_key(&original) => Err(MirrorFault::AlreadyBound),
            None => Ok(MirrorMove::BindEcho { put: original }),
        };
    }
    // A replayed add of a known id writes nothing.
    if named_put.is_some() || entries.iter().any(carries) {
        return Ok(MirrorMove::Known);
    }
    if let Some(&live) = standing.last() {
        // The platform shows our own put that stands and has no id yet: an echo that came without its send's key
        // binds to it, once.
        if made_here(live) && !bound.contains_key(&live) {
            return Ok(MirrorMove::BindEcho { put: live });
        }
        // The put that stands names another id. A platform holds one add per reactor and mark, so a newer add
        // takes its place and an OLDER one is stale (old `ProviderAdd`: `*occurred_at < live.value.occurred_at`).
        if fact.occurred_at < entries[live].occurred_at {
            return Ok(MirrorMove::Known);
        }
    }
    // A new id is a new entry of the chain (a re-add carries a new id).
    Ok(MirrorMove::Put)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        MirroredReaction { by: reactor(by), mark: mark.to_owned(), reaction_id: id.to_owned(), taken_back, occurred_at: Moment(at), echo_of: None }
    }

    fn none() -> BoundIds {
        BoundIds::new()
    }

    fn bound<const N: usize>(ids: [(usize, &str); N]) -> BoundIds {
        ids.into_iter().map(|(place, id)| (place, id.to_owned())).collect()
    }

    /// An add lands once by its id; a re-add with a new id is a new entry; a removal takes back the add its id
    /// names and no other; a removal of an id no entry carries is refused.
    #[test]
    fn an_add_lands_once_and_a_removal_takes_back_only_the_add_it_names() {
        let mut entries = Vec::new();
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x1", false)), Ok(MirrorMove::Put));
        entries.push(entry("a", "👍", true, Some("x1"), 1));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x1", false)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x9", true)), Err(MirrorFault::NothingToRemove));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x1", true)), Ok(MirrorMove::TakeBack));
        entries.push(entry("a", "👍", false, Some("x1"), 2));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x1", true)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x2", false)), Ok(MirrorMove::Put));
        entries.push(entry("a", "👍", true, Some("x2"), 3));
        entries.push(entry("a", "👍", true, Some("x3"), 4));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x2", true)), Ok(MirrorMove::Known), "a superseded add");
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "👍", "x3", true)), Ok(MirrorMove::TakeBack));
    }

    /// An id names one reaction: a fact of another reactor or mark that carries it is refused.
    #[test]
    fn an_id_of_another_reactor_or_mark_is_refused() {
        let entries = [entry("a", "👍", true, Some("x1"), 1)];
        assert_eq!(mirror_move(&entries, &none(), &fact("b", "👍", "x1", false)), Err(MirrorFault::NamesAnotherReaction));
        assert_eq!(mirror_move(&entries, &none(), &fact("a", "🎉", "x1", true)), Err(MirrorFault::NamesAnotherReaction));
    }

    /// The echo of a reaction sent from here writes nothing and is checked against the one entry it was sent
    /// for; a removal of it on the platform takes that entry back once.
    #[test]
    fn an_echo_binds_to_the_reaction_sent_from_here() {
        let sent = bound([(0, "s1")]);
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
        let sent_for = |at: usize| bound([(at, "s1")]);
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
        let sent = bound([(0, "s1"), (2, "s2")]);
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s1", true)), Ok(MirrorMove::Known), "the earlier put was taken back here already");
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s2", true)), Ok(MirrorMove::TakeBack));
        assert_eq!(mirror_move(&entries, &sent, &fact("a", "👍", "s2", false)), Ok(MirrorMove::Known), "and its echo writes nothing");
    }

    /// The old stale rule: an add older than the live put writes nothing; a newer one supersedes it.
    #[test]
    fn an_add_older_than_the_live_put_is_stale() {
        let entries = [entry("a", "👍", true, Some("x1"), 100)];
        assert_eq!(mirror_move(&entries, &none(), &fact_at("a", "👍", "x0", false, 99)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &none(), &fact_at("a", "👍", "x2", false, 100)), Ok(MirrorMove::Put));
        assert_eq!(mirror_move(&[], &none(), &fact_at("a", "👍", "x2", false, 0)), Ok(MirrorMove::Put));
    }

    /// Old `ingest_reaction`, the echo: the first echo of a put made here asks for its id to be SAVED as that put's
    /// one id, with the send's key or without it; the same id again is known; a SECOND id for the same put is
    /// refused; and the platform's later removal finds the put by the saved id.
    #[test]
    fn the_first_echo_is_saved_as_the_puts_one_id_and_a_second_id_for_it_is_refused() {
        let entries = [entry("a", "👍", true, None, 1), entry("b", "👍", true, None, 2), entry("a", "👍", false, None, 3), entry("a", "👍", true, Some("x1"), 4)];
        let echo = |id: &str, of: usize| MirroredReaction { echo_of: Some(of), ..fact("b", "👍", id, false) };
        assert_eq!(mirror_move(&entries, &none(), &echo("g1", 1)), Ok(MirrorMove::BindEcho { put: 1 }));
        assert_eq!(mirror_move(&entries, &none(), &fact("b", "👍", "g1", false)), Ok(MirrorMove::BindEcho { put: 1 }), "an echo that came without its send's key binds to the put that stands");
        let saved = bound([(1, "g1")]);
        assert_eq!(mirror_move(&entries, &saved, &echo("g1", 1)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &saved, &echo("g2", 1)), Err(MirrorFault::AlreadyBound), "a second id for one put");
        assert_eq!(mirror_move(&entries, &saved, &fact("b", "👍", "g1", true)), Ok(MirrorMove::TakeBack), "the removal finds the put by the saved id");
        assert_eq!(mirror_move(&entries, &saved, &fact("b", "👍", "g2", false)), Ok(MirrorMove::Put), "a newer add at the platform takes the bound put's place");
        assert_eq!(mirror_move(&entries, &none(), &echo("g1", 0)), Err(MirrorFault::EchoDiffers), "a put of another chain");
        assert_eq!(mirror_move(&entries, &saved, &MirroredReaction { echo_of: Some(1), ..fact("b", "👍", "x1", false) }), Err(MirrorFault::NamesAnotherReaction));
        let a_echo = |id: &str, of: usize| MirroredReaction { echo_of: Some(of), ..fact("a", "👍", id, false) };
        assert_eq!(mirror_move(&entries, &none(), &a_echo("g3", 3)), Err(MirrorFault::AlreadyBound), "a mirrored entry was never sent from here");
        assert_eq!(mirror_move(&entries, &none(), &a_echo("g3", 2)), Err(MirrorFault::AlreadyBound), "a take-back is no put");
        assert_eq!(mirror_move(&entries, &bound([(0, "g1"), (1, "g1")]), &fact("b", "👍", "g1", false)), Err(MirrorFault::EchoDiffers), "one id bound to two puts names none");
    }

    /// Two machines that were apart each put the mark; the platform removes one of the two adds: that put is taken
    /// back and its peer stands, so the removal of the other still finds a put to take back.
    #[test]
    fn a_removal_of_one_of_two_peer_puts_leaves_the_other_standing() {
        let mut entries = vec![entry("a", "👍", true, None, 1), entry("a", "👍", true, None, 2)];
        let ids = bound([(0, "s1"), (1, "s2")]);
        assert_eq!(mirror_move(&entries, &ids, &fact("a", "👍", "s2", true)), Ok(MirrorMove::TakeBack));
        entries.push(entry("a", "👍", false, Some("s2"), 3));
        assert_eq!(mirror_move(&entries, &ids, &fact("a", "👍", "s2", true)), Ok(MirrorMove::Known));
        assert_eq!(mirror_move(&entries, &ids, &fact("a", "👍", "s1", true)), Ok(MirrorMove::TakeBack), "the peer's put stood");
    }

    /// Old `require_mirror_target`: a fact lands only on a turn of a thread bound to the platform that reported it,
    /// and only for a reactor who may still write there; the platform is judged first.
    #[test]
    fn a_mirrored_fact_lands_only_in_a_thread_of_the_platform_that_reported_it() {
        let (here, other) = (Name::new("channels.test_platform"), Name::new("channels.other_platform"));
        assert_eq!(check_mirror_target(Some(&here), &here, true), Ok(()));
        assert_eq!(check_mirror_target(Some(&other), &here, true), Err(MirrorFault::OutsideItsPlatformsThread));
        assert_eq!(check_mirror_target(None, &here, false), Err(MirrorFault::OutsideItsPlatformsThread));
        assert_eq!(check_mirror_target(Some(&here), &here, false), Err(MirrorFault::Denied));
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
                match mirror_move(&entries, &none(), &fact) {
                    Ok(MirrorMove::Put) | Ok(MirrorMove::TakeBack) => {
                        entries.push(entry("a", "👍", !taken_back, Some(&fact.reaction_id), n as u64));
                        prop_assert_eq!(mirror_move(&entries, &none(), &fact), Ok(MirrorMove::Known));
                    }
                    Ok(MirrorMove::Known) => {}
                    Ok(MirrorMove::BindEcho { .. }) => prop_assert!(false, "every entry of this history is mirrored: none is made here"),
                    Err(fault) => prop_assert_eq!(fault, MirrorFault::NothingToRemove),
                }
            }
        }
    }
}
