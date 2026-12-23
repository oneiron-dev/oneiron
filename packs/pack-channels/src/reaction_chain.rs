//! The chain of a turn, a reactor and a mark: the shared rules of [`core_pack_api::reaction_chain`], named again here
//! for this pack's mirror, its reads and its send. One module, so a mark put in a room and a mark a platform mirrors
//! stand and fall by one rule. The rules' tests stand here.

pub use core_pack_api::reaction_chain::*;

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::register::Name;
    use core_pack_api::rows::scope::Moment;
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
        let mirrored = |put: bool, id: &str| ReactionEntry {
            origin: Some(id.to_owned()),
            ..entry("a", "👍", put)
        };
        let entries = [
            entry("a", "👍", true),
            entry("a", "👍", true),
            mirrored(false, "s1"),
        ];
        let bound = BoundIds::from([(0, "s1".to_owned()), (1, "s2".to_owned())]);
        assert_eq!(
            standing_in(&entries, &bound, &reactor("a"), "👍"),
            vec![1],
            "the put bound to s1 is taken back, its peer stands"
        );
        let superseded = [
            mirrored(true, "x1"),
            mirrored(true, "x2"),
            mirrored(false, "x1"),
        ];
        assert_eq!(
            standing_in(&superseded, &BoundIds::new(), &reactor("a"), "👍"),
            vec![1],
            "x2 took x1's place before x1's removal came"
        );
        let removed = [
            mirrored(true, "x1"),
            mirrored(true, "x2"),
            mirrored(false, "x2"),
        ];
        assert_eq!(
            standing_in(&removed, &BoundIds::new(), &reactor("a"), "👍"),
            Vec::<usize>::new()
        );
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
