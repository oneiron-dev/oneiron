// PORTED FROM crates/oneiron/src/edit_distance/proposal_text.rs @ fc850abbb26
//! Who wrote a change of a fork, over plain values: a stamp counts only for the actor bound to the
//! writing machine, and an erased actor's stamp names no one. Reading the stamp, resolving its token and
//! the machine's binding at the change's moment are the core's.

use std::collections::BTreeSet;

/// The stamp a change carries, as the caller read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeStamp<A> {
    /// The change carries no stamp of this pack's.
    Absent,
    /// The stamp's token resolves to no one, or the stamp spells an erased actor (FIX 10930, FIX 10933).
    NamesNoOne,
    /// The stamp's token resolves to `actor`. `honored`: the actor is of the stamp's class and is bound to
    /// the writing machine at the change's moment (old lines 423 to 424).
    Resolved { actor: A, honored: bool },
}

/// Who a change is attributed to (old lines 411 to 439).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeAuthor<A> {
    /// An honored stamp's actor.
    Stamped(A),
    /// The actor bound to the writing machine at the change's moment, where the stamp was absent or not
    /// honored.
    Registered(A),
    /// No one: the stamp names an erased actor, and it never falls back to the machine's binding.
    NamesNoOne,
    /// The writing machine itself, which no actor was bound to.
    DevicePeer,
}

/// Attributes one change (old lines 411 to 439), in the old order: an honored stamp; a stamp that names
/// no one; then the writing machine's binding; then the machine.
pub fn attribute_change<A>(stamp: ChangeStamp<A>, writer_binding: Option<A>) -> ChangeAuthor<A> {
    match stamp {
        ChangeStamp::Resolved { actor, honored: true } => ChangeAuthor::Stamped(actor),
        ChangeStamp::NamesNoOne => ChangeAuthor::NamesNoOne,
        ChangeStamp::Absent | ChangeStamp::Resolved { honored: false, .. } => {
            writer_binding.map_or(ChangeAuthor::DevicePeer, ChangeAuthor::Registered)
        }
    }
}

/// The rows the changes of a fork name as their sources, each once, in the order first seen (old lines
/// 364 to 381, FIX 11350). `per_change` is in the changes' causal order.
pub fn sources_in_first_seen_order<I: Ord + Copy>(
    per_change: impl IntoIterator<Item = impl IntoIterator<Item = I>>,
) -> Vec<I> {
    let mut seen = BTreeSet::new();
    per_change.into_iter().flatten().filter(|source| seen.insert(*source)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_10930_an_honored_stamp_names_its_actor_and_a_token_of_no_one_names_no_one() {
        assert_eq!(attribute_change(ChangeStamp::Resolved { actor: 'a', honored: true }, Some('b')), ChangeAuthor::Stamped('a'));
        assert_eq!(attribute_change(ChangeStamp::NamesNoOne, Some('b')), ChangeAuthor::NamesNoOne);
    }

    #[test]
    fn fix_10933_an_erased_actors_stamp_never_falls_back_to_the_machine() {
        assert_eq!(attribute_change::<char>(ChangeStamp::NamesNoOne, None), ChangeAuthor::NamesNoOne);
    }

    #[test]
    fn a_stamp_naming_another_machines_actor_falls_back_to_the_writers_binding() {
        let stamp = ChangeStamp::Resolved { actor: 'a', honored: false };
        assert_eq!(attribute_change(stamp.clone(), Some('b')), ChangeAuthor::Registered('b'));
        assert_eq!(attribute_change(stamp, None), ChangeAuthor::DevicePeer);
        assert_eq!(attribute_change(ChangeStamp::Absent, Some('b')), ChangeAuthor::Registered('b'));
        assert_eq!(attribute_change::<char>(ChangeStamp::Absent, None), ChangeAuthor::DevicePeer);
    }

    #[test]
    fn fix_11350_sources_are_named_once_in_first_seen_order() {
        let per_change = [vec![3, 1], vec![], vec![1, 2, 3], vec![4]];
        assert_eq!(sources_in_first_seen_order(per_change), vec![3, 1, 2, 4]);
    }
}
