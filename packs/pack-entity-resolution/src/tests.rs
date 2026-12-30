//! The pure parts: the rungs' rules as properties (the old linker's order, the vector rung's margin, the link served
//! to one reader, settle and take back), and the declaration's pin.

use crate::declaration;
use crate::forms::{Binding, Choice, Link, LinkState, MentionAt, Rung, link_key, provisional_id, provisional_key};
use crate::rungs::{self, Decided, Lookup, RoleRung, RoleWords};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{EntityBody, EntityId, TABLE_ENTITY};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, Stamp, key_in_parts};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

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
fn a_legacy_link_is_read_only_for_its_exact_span() {
    use crate::forms::{Need, NeedArgs, NeedOutput};
    use crate::{kinds, verbs};
    use core_pack_api::rows::store::Draft;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode, stamp};

    let home = Place::whole_world(entity(7).0);
    let old = link(Binding::Candidates(vec![]), Rung::Minted, LinkState::Suggested);
    let mut key = old.mention.turn.key.clone();
    key.extend_from_slice(b"/0/3");
    let draft = Draft::in_form(RowKey::new(kinds::LINK, key), kinds::LINK, home, &old).unwrap();
    let rows = Rows([draft.stamped(&stamp("legacy"))].into());
    let body = crate::body();
    let cx = call_of_a_person(home, 2, Default::default());
    let core = BodyAlone::new(&body, cx, rows, []);
    let need = |mention| {
        let args = NeedArgs {
            mention,
            leaves_vault: false,
        };
        let answer = core.call(&verbs::NEED, encode(&args)).unwrap();
        proofs_host::decode::<NeedOutput>(&answer.output).need
    };
    assert_eq!(need(old.mention.clone()), Need::Proceed { candidates: vec![] });
    assert_eq!(need(MentionAt { end: 9, ..old.mention }), Need::NoLink);
}

#[test]
fn recheck_stops_reading_at_the_last_requested_unsure_link() {
    use crate::forms::RecheckOutput;
    use crate::{keys, kinds, verbs};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::store::{Draft, View};
    use core_pack_api::{ActInput, CompiledBody};
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, stamp};
    use std::cell::Cell;

    struct Counted<'a> {
        rows: &'a Rows,
        read: Cell<usize>,
    }

    impl View for Counted<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.rows.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.rows.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.rows.seq()
        }

        fn scan_range(
            &self,
            table: &Name,
            from: &[u8],
            to: Option<&[u8]>,
            limit: usize,
        ) -> Vec<(Vec<u8>, Row)> {
            let page = self.rows.scan_range(table, from, to, limit);
            self.read.set(self.read.get() + page.len());
            page
        }
    }

    let home = Place::whole_world(entity(7).0);
    let mut rows = Rows::default();
    for message in 0..4 {
        let mut item = link(Binding::Candidates(vec![]), Rung::Minted, LinkState::Unsure);
        item.mention.message = message;
        if message == 0 {
            item.state = LinkState::Settled;
        }
        let draft = Draft::in_form(link_key(&item.mention), kinds::LINK, home, &item).unwrap();
        let (key, row) = draft.stamped(&stamp("link"));
        rows.0.insert(key, row);
    }

    let body = crate::body();
    let cx = call_of_a_person(home, 2, Default::default());
    let mut core = BodyAlone::new(&body, cx, rows, []);
    let all = core.call(&verbs::RECHECK, vec![]).unwrap();
    assert_eq!(proofs_host::decode::<RecheckOutput>(&all.output).read, 3);

    core.cx.settings.insert(keys::RECHECK_TURNS_PER_RUN, Value::Int(2));
    let counted = Counted {
        rows: &core.rows,
        read: Cell::new(0),
    };
    let input = ActInput::default().encode();
    let answer = body.call(&verbs::RECHECK, &core.cx, &counted, &input, &core).unwrap();
    assert_eq!(proofs_host::decode::<RecheckOutput>(&answer.output).read, 2);
    assert_eq!(counted.read.get(), 3, "one settled and two unsure, not the fourth");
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

fn keyed(name: &str) -> Vec<EntityId> {
    if name == "Ann Lee" { vec![entity(1)] } else { vec![] }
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

/// One thing a person answers to a mention.
#[derive(Clone, Copy, Debug)]
enum Answer {
    /// It is this one of its candidates.
    ThisOne(usize),
    /// It is not this one of those it names.
    NotThatOne(usize),
    /// It is this entity of its kind: where nobody was found, or nobody is left.
    Somebody(u8),
    TakeBack,
}

fn answer() -> impl Strategy<Value = Answer> {
    prop_oneof![
        (0usize..4).prop_map(Answer::ThisOne),
        (0usize..4).prop_map(Answer::NotThatOne),
        (0u8..5).prop_map(Answer::Somebody),
        Just(Answer::TakeBack),
    ]
}

/// Of few entities, so that whom the key finds and whom the answers are about often meet.
fn few(most: usize) -> impl Strategy<Value = Vec<EntityId>> {
    let some = prop::collection::btree_set(0u8..5, 0..=most);
    some.prop_map(|some| some.into_iter().map(entity).collect())
}

/// What the lookup bound a mention to before any answer.
fn found() -> impl Strategy<Value = Binding> {
    prop_oneof![
        few(3).prop_map(rungs::binding_of),
        Just(Binding::Provisional(entity(90).0)),
    ]
}

/// A link after the answers given to it in turn, and everyone the answers that stand took out of
/// it: told from the answers themselves, not from what the link keeps of them.
fn answered(found: Binding, answers: &[Answer]) -> (Link, BTreeSet<EntityId>) {
    let mut now = link(found, Rung::ExactKey, LinkState::Unsure);
    let (mut out, mut out_before) = (BTreeSet::new(), BTreeSet::new());
    for answer in answers {
        let named = rungs::entities(&now.binding);
        let nth = |of: Vec<EntityId>, pick: usize| of.get(pick % of.len().max(1)).copied();
        let choice = match *answer {
            Answer::ThisOne(pick) => nth(rungs::candidates_of(&now), pick).map(Choice::Entity),
            Answer::NotThatOne(pick) => nth(named.clone(), pick).map(Choice::Apart),
            Answer::Somebody(n) => named.is_empty().then(|| Choice::Entity(entity(n))),
            Answer::TakeBack => {
                let Some(back) = rungs::unsettled(&now, Moment(2)) else {
                    continue;
                };
                // Of a link no person answered, the take-back is itself "not that one".
                out = match now.state {
                    LinkState::Settled => std::mem::take(&mut out_before),
                    LinkState::Suggested | LinkState::Unsure => named.into_iter().collect(),
                };
                now = back;
                continue;
            }
        };
        let Some(choice) = choice else { continue };
        let of_its_kind = named.is_empty();
        let next = rungs::settled(&now, &choice, None, of_its_kind, Moment(2)).unwrap();
        let mut out_now = out.clone();
        if let Choice::Entity(one) = choice {
            out_now.extend(named);
            out_now.remove(&one);
        } else if let Choice::Apart(one) = choice {
            out_now.insert(one);
        }
        // The same answer given again keeps what the first one kept.
        if now.state != LinkState::Settled || next.binding != now.binding {
            out_before = out;
        }
        (now, out) = (next, out_now);
    }
    (now, out)
}

/// A mention said after the answered one: which of those before it it goes back to (0 is the
/// answered one), and whom the key finds by its name (`None`: it is a pronoun).
type Later = (Option<usize>, Option<Vec<EntityId>>);

fn later() -> impl Strategy<Value = Vec<Later>> {
    let back = prop::option::weighted(0.9, 0usize..8);
    let one = (back, prop::option::weighted(0.7, few(2)));
    prop::collection::vec(one, 1..7).prop_map(|mut said| {
        for (at, (back, _)) in said.iter_mut().enumerate() {
            *back = back.map(|back| back % (at + 1));
        }
        said
    })
}

/// The later mentions as the lookup decides them, where `stored` holds the links some of them
/// have. `in_turn`: the answered mention is the first of their turn; else it is an earlier turn's.
fn decided(
    answered: &Link,
    later: &[Later],
    stored: &[Option<Link>],
    in_turn: bool,
) -> Vec<rungs::Decision> {
    let taken = |link: &Link| rungs::Stored {
        shown: link.binding.clone(),
        link: link.clone(),
    };
    let first = usize::from(in_turn);
    let antecedent = |(back, _): &Later| Some(((*back)? + first).checked_sub(1)? as u32);
    let antecedents = std::iter::repeat_n(None, first).chain(later.iter().map(antecedent));
    let to_the_earlier = |(back, _): &Later| *back == Some(0) && !in_turn;
    let context: Vec<(u32, Option<rungs::Stored>)> = (0u32..)
        .zip(later)
        .filter(|(_, said)| to_the_earlier(said))
        .map(|(at, _)| (at, Some(taken(answered))))
        .collect();
    let bindings: Vec<(u32, Option<Binding>)> = context
        .iter()
        .map(|(at, _)| (*at, Some(answered.binding.clone())))
        .collect();
    let inherit = rungs::inherited_from(antecedents.collect(), &bindings, &[]);
    let own = in_turn.then(|| Some(taken(answered)));
    let stored: Vec<Option<rungs::Stored>> = own
        .into_iter()
        .chain(stored.iter().map(|link| link.as_ref().map(taken)))
        .collect();
    let names: Vec<Option<usize>> = std::iter::repeat_n(None, first)
        .chain((0..later.len()).map(|at| later[at].1.as_ref().map(|_| at)))
        .collect();
    let keyed = |at: usize| later[at].1.clone().unwrap_or_default();
    let by_name = |at: usize| match keyed(at) {
        none if none.is_empty() => {
            let row = entity(100 + at as u8).0;
            (Binding::Provisional(row), Rung::Minted, 0.0)
        }
        hits => (rungs::binding_of(hits), Rung::ExactKey, 1.0),
    };
    let confidences = vec![0.5; names.len()];
    let mut all = rungs::decide_mentions_with_stored(
        &inherit,
        &stored,
        &context,
        &names,
        &confidences,
        keyed,
        by_name,
    );
    all.split_off(first)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_096))]

    /// The law of the row `resolve-person-fix-hold-2`: A PERSON'S ANSWER STANDS OVER THE KEY.
    /// Whatever was answered to a mention, and however many mentions lie between, no mention that
    /// goes back to it is anyone the answers took out, also where the key finds that one by its
    /// name. Where no answer took them out, a name the key finds keeps its own: a pair is no merge.
    #[test]
    fn a_persons_answer_stands_over_the_key_for_every_mention_that_goes_back_to_it(
        found in found(),
        answers in prop::collection::vec(answer(), 0..5),
        later in later(),
        heard in prop::collection::vec(any::<bool>(), 7),
    ) {
        let (answered, out) = answered(found, &answers);
        let first_answer = answered
            .before
            .as_ref()
            .is_some_and(|before| before.state != LinkState::Settled);
        let names_one = matches!(answered.binding, Binding::Known(_));
        let decisions = decided(&answered, &later, &[], true);
        // Which mentions take their link from the answer: the answered one, and on from there.
        let mut takes = vec![answered.state == LinkState::Settled];
        for ((back, hits), decision) in later.iter().zip(&decisions) {
            let behind = back.is_some_and(|back| takes[back]);
            let took = behind && matches!(decision, Some((_, Rung::Context, _)));
            takes.push(took);
            if took {
                let binding = decision.as_ref().map(|(binding, _, _)| binding);
                prop_assert_eq!(binding, Some(&answered.binding), "the answer, whole");
            }
            if behind {
                let named = decision.iter().flat_map(|(binding, _, _)| rungs::entities(binding));
                let mut brought_back = named.filter(|one| out.contains(one));
                prop_assert_eq!(brought_back.next(), None, "the answers took that one out");
                let nobody_left = rungs::no_candidate_left(&answered.binding);
                prop_assert!(took || !nobody_left, "not even another of the name");
            }
            let hits = hits.clone().unwrap_or_default();
            let none_out = first_answer && names_one && !hits.iter().any(|hit| out.contains(hit));
            if !hits.is_empty() && (!behind || none_out) {
                let own = Some((rungs::binding_of(hits), Rung::ExactKey, 1.0));
                prop_assert_eq!(decision, &own, "the key's own hits are kept");
            }
        }
        // An answer in an earlier turn stands as one in the same turn.
        prop_assert_eq!(&decided(&answered, &later, &[], false), &decisions);
        // What the entry that hears stored of some of them changes nothing of what a read says.
        let suggested = |(binding, rung, confidence): (Binding, Rung, f32)| Link {
            binding,
            rung,
            confidence,
            state: LinkState::Suggested,
            before: None,
            ..answered.clone()
        };
        let stored: Vec<Option<Link>> = decisions
            .iter()
            .zip(&heard)
            .map(|(decision, heard)| decision.clone().filter(|_| *heard).map(suggested))
            .collect();
        for in_turn in [true, false] {
            let again = decided(&answered, &later, &stored, in_turn);
            for ((again, first), stored) in again.iter().zip(&decisions).zip(&stored) {
                match (again, stored) {
                    (Some((binding, _, _)), Some(link)) => prop_assert_eq!(binding, &link.binding),
                    _ => prop_assert_eq!(again, first),
                }
            }
        }
    }
}

/// Two labels of one kind may match names by two rules. The key finds an entity for a mention by
/// the rule of the mention's OWN label, and it finds one "under every label" exactly where it does
/// under each label of the kind. Over every map of three labels to two kinds or none.
#[test]
fn the_key_finds_by_the_rule_of_the_mentions_own_label_and_under_every_label_means_under_each() {
    let kinds = [rungs::PEOPLE_PERSON_KIND, "map.place"];
    let given = [None, Some(kinds[0]), Some(kinds[1])];
    let crag = |kind: &str| {
        let kind = Name::parse(kind).unwrap();
        let id = entity(7).0;
        let stamp = Stamp {
            who: id,
            when: Moment(1),
            basis: id,
            machine: id,
        };
        let body = EntityBody::new(kind.clone(), "Crag").with("alias.0", "Ridge");
        let body = postcard::to_allocvec(&body).unwrap();
        Row::new(kind, Place::whole_world(id), stamp, body)
    };
    for map in 0..27 {
        let labels: BTreeMap<String, String> = ["person", "place", "role"]
            .into_iter()
            .zip([map % 3, map / 3 % 3, map / 9])
            .filter_map(|(label, kind)| Some((label.to_string(), given[kind]?.to_string())))
            .collect();
        for (its_kind, asked) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let (entity, asked) = (crag(kinds[its_kind]), kinds[asked]);
            for name in ["Crag", "Ridge", "Peak"] {
                let of_the_kind = kinds[its_kind] == asked;
                let by_label = of_the_kind && name == "Crag";
                let by_either = of_the_kind && name != "Peak";
                let finds = |label: &str| rungs::finds(&entity, label, asked, name);
                assert_eq!(finds("person"), by_either, "a person's former name too");
                let place = if asked == kinds[0] {
                    by_either
                } else {
                    by_label
                };
                assert_eq!(finds("place"), place, "another's label alone");
                let each: Vec<bool> = labels
                    .iter()
                    .filter(|(_, kind)| *kind == asked)
                    .map(|(label, _)| finds(label))
                    .collect();
                let under_each = match each.is_empty() {
                    true => by_label,
                    false => each.iter().all(|found| *found),
                };
                let every = rungs::finds_under_every_label(&entity, &labels, asked, name);
                assert_eq!(every, under_each, "{labels:?} {asked} {name}");
            }
        }
    }
}

#[test]
fn entity_resolution_form_walker_covers_every_declared_verb() {
    use core_pack_api::{FormNames, forms::Walked};

    let mut probe = FormNames::default();
    crate::forms(&mut probe);
    probe.against(&declaration()).unwrap();
    for (name, kind) in probe.0 {
        assert!(matches!(kind, Walked::Form(_)), "{name} needs a typed form");
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 9605e184e923170f7311d2f86d6364f0da8740d107687006e3da242b6d8a8831");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
