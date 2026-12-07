//! The pure parts: the rungs' rules as properties (the old linker's order, the vector rung's margin, the link served
//! to one reader, settle and take back), and the declaration's pin.

use crate::declaration;
use crate::forms::{Binding, Choice, Link, LinkState, MentionAt, Rung, link_key, provisional_id, provisional_key};
use crate::rungs::{self, Decided, Lookup, RoleRung, RoleWords, same_name};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, key_in_parts};
use proptest::prelude::*;
use std::collections::BTreeMap;

fn entity(n: u8) -> EntityId {
    EntityId(Id::of(Purpose::new("resolve.test"), &[&[n]]))
}

fn mention() -> MentionAt {
    MentionAt { turn: RowKey::by_id(TABLE_ENTITY, entity(200).0), message: 0, start: 3, end: 8 }
}

fn link(binding: Binding, rung: Rung, state: LinkState) -> Link {
    Link { mention: mention(), observation: RowKey::new(crate::HEARD_OBSERVATION, mention().turn.key), binding, rung, confidence: 0.5, state, before: None, at: Moment(1) }
}

fn role_words() -> RoleWords {
    RoleWords::read(std::str::from_utf8(declaration::ROLE_WORDS).unwrap())
}

#[test]
fn the_declaration_pins_the_same_every_time() {
    assert_eq!(declaration().pin(), declaration().pin());
}

#[test]
fn a_link_key_hangs_on_the_turns_stored_id_in_parts_and_one_name_of_a_kind_and_a_possessor_has_one_provisional_key() {
    assert!(key_in_parts(&link_key(&mention()).key), "the link goes with an erase by its parts");
    let other = MentionAt { start: 30, ..mention() };
    assert_ne!(link_key(&mention()), link_key(&other), "two mentions of one turn have two keys");
    let home = Place::whole_world(entity(7).0);
    let id = provisional_id(&home, "person", "Bo  Quint", None);
    assert_eq!(id, provisional_id(&home, "person", "bo quint", None), "one name in its normal form is one row");
    assert_ne!(id, provisional_id(&home, "place", "Bo Quint", None), "the row is of one kind");
    assert_ne!(id, provisional_id(&Place::whole_world(entity(8).0), "person", "Bo Quint", None), "and of one place");
    let (mine, yours) = (provisional_id(&home, "person", "my manager", Some(&entity(1))), provisional_id(&home, "person", "my manager", Some(&entity(2))));
    assert_ne!(mine, yours, "FIX LINKER-ROLE-PROVISIONAL-PER-SPEAKER: a role phrase's row is its possessor's alone");
    let (first, second) = (link_key(&mention()), link_key(&other));
    assert!(provisional_key(&id, &first).key.starts_with(&id.to_stored()), "one read by the prefix of its id finds it");
    assert_ne!(provisional_key(&id, &first), provisional_key(&id, &second), "a row made anew from another observation has a key no erase closed");
}

#[test]
fn a_link_is_served_with_no_entity_the_reader_is_not_shown_and_then_never_as_settled() {
    let lookup = link(Binding::Candidates(vec![entity(1), entity(2)]), Rung::ExactKey, LinkState::Unsure);
    let settled = rungs::settled(&lookup, &Choice::Entity(entity(1)), None, false, Moment(2)).unwrap();
    let all = rungs::served(settled.clone(), |_| true);
    assert_eq!(all, settled, "a reader shown every entity is served the stored link");
    let gone = rungs::served(settled.clone(), |shown| *shown != entity(1));
    assert_eq!((&gone.binding, gone.state), (&Binding::Candidates(vec![]), LinkState::Unsure), "the entity is gone: no candidate, not settled");
    assert_eq!(gone.before.map(|before| before.binding), Some(Binding::Known(entity(2))), "and what it was before names only what the reader is shown");
    assert!(rungs::no_candidate_left(&Binding::Candidates(vec![])) && !rungs::no_candidate_left(&lookup.binding));
}

#[test]
fn a_known_link_the_lookup_made_is_taken_back_as_not_that_entity_and_a_second_take_back_restores_it() {
    let known = link(Binding::Known(entity(1)), Rung::ExactKey, LinkState::Suggested);
    let back = rungs::unsettled(&known, Moment(2)).unwrap();
    assert_eq!((&back.binding, back.state, back.rung), (&Binding::Candidates(vec![]), LinkState::Settled, Rung::Settled), "a person's answer: it stands over a replay");
    assert_eq!(rungs::settled(&back, &Choice::Entity(entity(9)), None, true, Moment(3)).unwrap().binding, Binding::Known(entity(9)), "an entity of the label's kind is taken when no candidate is left");
    assert_eq!(rungs::settled(&back, &Choice::Entity(entity(9)), None, false, Moment(3)), None, "and no other");
    let again = rungs::unsettled(&back, Moment(3)).unwrap();
    assert_eq!(Link { at: known.at, ..again }, known, "the take-back of the take-back");
}

#[test]
fn a_role_phrase_is_my_and_one_fixed_role_word_and_nothing_else() {
    let words = role_words();
    assert_eq!(words.role_word("my manager").as_deref(), Some("manager"));
    assert_eq!(words.role_word("My  Manager").as_deref(), Some("manager"), "any case, any run of spaces");
    assert_eq!(words.role_word("my boss").as_deref(), Some("boss"));
    for not in ["manager", "our manager", "my new manager", "my chief", ""] {
        assert_eq!(words.role_word(not), None, "{not:?} names no role: no synonym is read");
    }
}

#[test]
fn two_names_are_one_key_with_case_and_runs_of_space_set_aside() {
    assert!(same_name("Ann  Lee", "ann lee"));
    assert!(!same_name("Ann Lee", "Ann Leigh"));
}

#[test]
fn the_role_rung_links_two_or_one_approved_and_leaves_one_unsure_edge_to_the_provisional() {
    let one = |approved| BTreeMap::from([(entity(1), approved)]);
    assert_eq!(rungs::role_rung(&one(true)), RoleRung::Link(vec![entity(1)]));
    assert_eq!(rungs::role_rung(&one(false)), RoleRung::Unsure);
    let two = BTreeMap::from([(entity(1), false), (entity(2), false)]);
    assert_eq!(rungs::role_rung(&two), RoleRung::Link(two.keys().copied().collect()), "two unsure edges are candidates, a question");
    assert_eq!(rungs::role_rung(&BTreeMap::new()), RoleRung::Abstain);
}

fn entities() -> impl Strategy<Value = Vec<EntityId>> {
    prop::collection::btree_set(0u8..20, 0..5).prop_map(|set| set.into_iter().map(entity).collect())
}

proptest! {
    /// ENTRES-I3: the key is looked up before anything is minted: a real entity the key finds wins over every
    /// other rung, and nothing is minted while the key or a provisional row of the name finds something.
    #[test]
    fn the_key_is_looked_up_before_anything_is_minted(keyed in entities(), sounds in entities(), provisional in any::<bool>(), role in any::<bool>()) {
        let lookup = Lookup { keyed: keyed.clone(), provisional: if provisional { vec![entity(99).0] } else { vec![] }, role_word: role, role_hits: BTreeMap::new(), sounds_like: sounds };
        match rungs::decide(&lookup) {
            Decided::Bound(binding, Rung::ExactKey) if !keyed.is_empty() => prop_assert_eq!(binding, rungs::binding_of(keyed)),
            Decided::Mint => prop_assert!(keyed.is_empty() && !provisional),
            Decided::Bound(_, rung) => prop_assert!(keyed.is_empty() && (rung != Rung::ExactKey || provisional)),
        }
    }

    /// OF-123 of the old linker: one person who only sounds like the name is no link (the mention mints, the late
    /// pass asks); two or more are candidates. One only an unsure role edge names stops the sound rung.
    #[test]
    fn one_sound_alike_mints_and_two_are_candidates_and_an_unsure_role_asks_no_sound(sounds in entities(), unsure_role in any::<bool>()) {
        let role_hits = if unsure_role { BTreeMap::from([(entity(50), false)]) } else { BTreeMap::new() };
        let lookup = Lookup { role_word: true, role_hits, sounds_like: sounds.clone(), ..Lookup::default() };
        let decided = rungs::decide(&lookup);
        if sounds.len() >= 2 && !unsure_role {
            prop_assert_eq!(decided, Decided::Bound(Binding::Candidates(sounds), Rung::SoundsLike));
        } else {
            prop_assert_eq!(decided, Decided::Mint);
        }
    }

    /// The vector rung orders two or more candidates and removes none; it moves only the winner to the front.
    #[test]
    fn the_vector_rung_removes_no_candidate(scores in prop::collection::vec(-1.0f32..1.0, 2..6), margin in 0i64..300) {
        let candidates: Vec<(EntityId, Option<Vec<f32>>)> = scores.iter().enumerate().map(|(i, s)| (entity(i as u8), Some(vec![*s, (1.0 - s * s).max(0.0).sqrt()]))).collect();
        let ids: Vec<EntityId> = candidates.iter().map(|(id, _)| *id).collect();
        if let Some(ranked) = rungs::rank_by_vector(&[1.0, 0.0], &candidates, -1.0, margin) {
            let mut sorted = ranked.clone();
            sorted.sort();
            let mut all = ids.clone();
            all.sort();
            prop_assert_eq!(sorted, all, "the same set");
            let rest: Vec<EntityId> = ids.iter().copied().filter(|id| *id != ranked[0]).collect();
            prop_assert_eq!(&ranked[1..], &rest[..], "the rest in their order");
        }
    }

    /// A person with no public description has no vector and outranks nobody: the rung keeps the order.
    #[test]
    fn a_candidate_with_no_vector_lets_the_vector_rung_order_nobody(missing in 0usize..3) {
        let mut candidates: Vec<(EntityId, Option<Vec<f32>>)> = (0..3).map(|i| (entity(i as u8), Some(vec![1.0, i as f32]))).collect();
        candidates[missing].1 = None;
        prop_assert_eq!(rungs::rank_by_vector(&[1.0, 0.0], &candidates, -1.0, 0), None);
    }

    /// A contact the reader may not read counts as absent: the link served names none.
    #[test]
    fn the_link_served_to_a_reader_names_no_entity_he_does_not_read(named in entities(), unread in prop::collection::btree_set(0u8..20, 0..5)) {
        let reads = |e: &EntityId| !unread.iter().any(|n| entity(*n) == *e);
        let served = rungs::for_reader(&rungs::binding_of(named.clone()), reads);
        prop_assert!(rungs::entities(&served).iter().all(reads));
        let kept: Vec<EntityId> = named.iter().copied().filter(|e| reads(e)).collect();
        prop_assert_eq!(rungs::entities(&served), kept);
    }

    /// FIX 3327 of the old code: a take-back restores only what still stands as the settle left it, and restores
    /// the link before THAT settle, whole.
    #[test]
    fn a_take_back_restores_the_earlier_decision_only_while_the_settle_stands(named in entities(), pick in 0usize..20) {
        prop_assume!(!named.is_empty());
        let before = link(Binding::Candidates(named.clone()), Rung::SoundsLike, LinkState::Unsure);
        let (first, second) = (named[pick % named.len()], named[(pick + 1) % named.len()]);
        let settled = rungs::settled(&before, &Choice::Entity(first), None, false, Moment(2)).unwrap();
        prop_assert_eq!(&settled.binding, &Binding::Known(first));
        prop_assert_eq!(settled.state, LinkState::Settled);
        // The old rule of `I/settlement.rs` lines 34 to 43: a choice is one of the ask's candidates, the second time too.
        prop_assert_eq!(rungs::settled(&before, &Choice::Entity(entity(200)), None, false, Moment(2)), None);
        prop_assert_eq!(rungs::settled(&settled, &Choice::Entity(entity(200)), None, false, Moment(3)), None);
        let again = rungs::settled(&settled, &Choice::Entity(second), None, false, Moment(3)).unwrap();
        prop_assert_eq!(rungs::settled(&settled, &Choice::Entity(first), None, false, Moment(3)).unwrap().before, settled.before.clone(), "the same answer given again keeps what the first kept");
        // One answer taken back: the decision the lookup made, whole.
        let once = rungs::unsettled(&settled, Moment(3)).unwrap();
        prop_assert_eq!(Link { at: before.at, ..once }, before.clone(), "the decision before the settle");
        // The old take-back undoes ONE settle (each settle recorded its own inverse): the take-back of a second
        // answer restores the first answer, never the lookup's decision past it.
        let restored = rungs::unsettled(&again, Moment(4)).unwrap();
        if first == second {
            prop_assert_eq!(Link { at: before.at, ..restored.clone() }, before.clone(), "the same answer twice is one answer: the decision before it");
        } else {
            prop_assert_eq!(Link { at: settled.at, before: settled.before.clone(), ..restored.clone() }, settled.clone(), "one step back: the answer before the second settle");
            prop_assert_eq!(rungs::unsettled(&restored, Moment(5)), None, "nothing stands to take back");
        }
        let rewritten = Link { state: LinkState::Suggested, rung: Rung::ExactKey, ..again };
        prop_assert_eq!(rungs::unsettled(&rewritten, Moment(5)), None, "a link changed since the settle is not taken back");
    }
}

#[test]
fn the_vector_rung_puts_nobody_first_under_the_margin_and_on_a_tie_or_nan() {
    let two = |a: f32, b: f32| vec![(entity(1), Some(vec![a, (1.0 - a * a).sqrt()])), (entity(2), Some(vec![b, (1.0 - b * b).sqrt()]))];
    assert_eq!(rungs::rank_by_vector(&[1.0, 0.0], &two(0.5, 0.9), -1.0, 50), Some(vec![entity(2), entity(1)]), "a clear lead is put first");
    assert_eq!(rungs::rank_by_vector(&[1.0, 0.0], &two(0.88, 0.9), -1.0, 50), None, "a lead of 0.02 is under 50 thousandths");
    assert_eq!(rungs::rank_by_vector(&[1.0, 0.0], &two(0.9, 0.9), -1.0, 0), Some(vec![entity(1), entity(2)]), "a tie keeps the key's order");
    assert_eq!(rungs::rank_by_vector(&[0.0, 0.0], &two(0.5, 0.9), -1.0, 0), None, "a NaN cosine fails both comparisons");
    assert_eq!(rungs::rank_by_vector(&[1.0, 0.0], &two(0.5, 0.9), 0.95, 0), None, "a winner under the floor");
}

#[test]
fn a_hint_narrows_only_two_or_more_candidates_and_only_to_one_of_them() {
    let two = Binding::Candidates(vec![entity(1), entity(2)]);
    assert_eq!(rungs::hinted(two.clone(), Some(entity(2))), (Binding::Known(entity(2)), true));
    assert_eq!(rungs::hinted(two.clone(), Some(entity(3))), (two, false), "a pick outside the candidates is no pick");
    assert_eq!(rungs::hinted(Binding::Known(entity(1)), Some(entity(2))), (Binding::Known(entity(1)), false));
}

#[test]
fn apart_takes_one_entity_out_of_the_candidates_and_applies_to_no_other() {
    let two = link(Binding::Candidates(vec![entity(1), entity(2)]), Rung::ExactKey, LinkState::Unsure);
    assert_eq!(rungs::settled(&two, &Choice::Apart(entity(1)), None, false, Moment(2)).unwrap().binding, Binding::Known(entity(2)));
    assert_eq!(rungs::settled(&two, &Choice::Apart(entity(3)), None, false, Moment(2)), None);
    assert_eq!(rungs::settled(&two, &Choice::SomeoneNew, None, false, Moment(2)), None, "someone new needs the entity put");
}

/// The rungs as `by_name` for the arms: a name found by the key is known; any other mints.
fn by_name(name: &str) -> (Binding, Rung, f32) {
    if name == "Ann Lee" { (Binding::Known(entity(1)), Rung::ExactKey, 1.0) } else { (Binding::Candidates(vec![]), Rung::Minted, 0.0) }
}

fn keyed(name: &str) -> Vec<EntityId> {
    if name == "Ann Lee" { vec![entity(1)] } else { vec![] }
}

#[test]
fn a_pronoun_takes_its_earlier_antecedents_link_and_an_antecedent_that_is_not_earlier_is_none() {
    let inherit = rungs::inherited_from(vec![None, Some(0), Some(3), Some(2)], &[], &[]);
    assert_eq!(inherit, vec![None, Some(rungs::Inherit::InTurn(0)), None, Some(rungs::Inherit::InTurn(2))], "only an earlier mention is an antecedent (mention 2 names a later one)");
    let decided = rungs::decide_mentions(&inherit, &[Some("Ann Lee"), None, None, Some("Bo")], &[0.9, 0.8, 0.7, 0.6], keyed, by_name);
    assert_eq!(decided[1], Some((Binding::Known(entity(1)), Rung::Context, 0.8)), "the pronoun takes Ann Lee's link");
    assert_eq!(decided[2], None, "a mention with no text and nothing to take is not linked");
    assert_eq!(decided[3].as_ref().map(|d| d.1), Some(Rung::Minted), "an antecedent that links nothing gives nothing to take: the name is looked up");
}

#[test]
fn a_name_the_key_misses_takes_its_antecedents_link_and_a_name_the_key_finds_keeps_its_own() {
    let inherit = rungs::inherited_from(vec![None, Some(0), Some(0)], &[], &[]);
    let decided = rungs::decide_mentions(&inherit, &[Some("Bo Quint"), Some("Bo"), Some("Ann Lee")], &[1.0, 0.5, 0.5], keyed, |_| (Binding::Provisional(entity(9).0), Rung::Minted, 0.0));
    assert_eq!(decided[1], Some((Binding::Provisional(entity(9).0), Rung::Context, 0.5)), "no twin of the antecedent is made");
    assert_eq!(decided[2], Some((Binding::Known(entity(1)), Rung::ExactKey, 1.0)), "the key's own hit is kept: a pair is no merge");
}

proptest! {
    /// The old order of `Coref`: a speaker link stands over a link to an earlier turn, which stands over the
    /// antecedent in the turn; an index past the mentions is passed over.
    #[test]
    fn a_speaker_link_stands_over_a_context_link_which_stands_over_the_antecedent(n in 1usize..6, context in prop::collection::vec(0u32..8, 0..4), speakers in prop::collection::vec(0u32..8, 0..4)) {
        let antecedents: Vec<Option<u32>> = (0..n).map(|i| i.checked_sub(1).map(|a| a as u32)).collect();
        let context: Vec<(u32, Option<Binding>)> = context.into_iter().map(|m| (m, Some(Binding::Known(entity(7))))).collect();
        let slots = rungs::inherited_from(antecedents, &context, &speakers);
        prop_assert_eq!(slots.len(), n);
        for (index, slot) in slots.iter().enumerate() {
            let i = index as u32;
            let expected = if speakers.contains(&i) {
                Some(rungs::Inherit::Nobody)
            } else if context.iter().any(|(m, _)| *m == i) {
                Some(rungs::Inherit::Link(Some(Binding::Known(entity(7)))))
            } else {
                index.checked_sub(1).map(rungs::Inherit::InTurn)
            };
            prop_assert_eq!(slot, &expected);
        }
    }
}

#[test]
fn only_a_link_the_key_or_an_antecedent_made_and_no_person_answered_could_be_through_a_provisional_row() {
    let made = |rung, state| link(Binding::Known(entity(1)), rung, state);
    assert!(rungs::could_be_through_the_row(&made(Rung::ExactKey, LinkState::Suggested)), "the key's link");
    assert!(rungs::could_be_through_the_row(&made(Rung::Context, LinkState::Unsure)), "a link taken from an antecedent, marked unsure since");
    assert!(!rungs::could_be_through_the_row(&made(Rung::ExactKey, LinkState::Settled)), "a person's answer is not the lookup's");
    assert!(!rungs::could_be_through_the_row(&made(Rung::Role, LinkState::Suggested)), "another rung did not go through the row");
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 3fa54441c7739aad458b79a8cef441409f23e95c84162be04a1341b1e5a23562");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
