//! The places an ask or a search names (`inside`), and the Setting for an ask that names none: two facets of one world,
//! alpha and beta, and acts at alpha.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{AskArgs, Reply, Step, StepArgs, TimeWindow};
use pack_recall_ranking::{keys, verbs};
use proofs_host::linking_pack::{link, node};
use proofs_host::{Vault, decode, done};
use serde_json::json;
use std::collections::BTreeSet;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("recall.inside_test"), &[name.as_bytes()])
}

fn alpha() -> Place {
    let facet = Axis::One(id("alpha"));
    Place { facet, ..home() }
}

fn beta() -> Place {
    let facet = Axis::One(id("beta"));
    Place { facet, ..home() }
}

/// `question` asked at `effort` inside `places`.
fn asked(question: &str, effort: Effort, places: &[Place]) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some(effort.name().into()),
        rows: Some(20),
        inside: places.to_vec(),
        ..AskArgs::default()
    }
}

/// `recall.ask` by an act at alpha, of the Owner (`None`) or a person on the device.
fn ask_at_alpha(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs) -> Reply {
    decode(&done(ask_answer(vault, who, args, alpha()), &verbs::ASK).0)
}

/// `memory.search` by the same: each row it found, with its score.
fn search_at_alpha(
    vault: &mut Vault,
    who: Option<KeyHandle>,
    words: &str,
    places: &[Place],
) -> Vec<(RowKey, f32)> {
    let query = SearchQuery {
        words: Some(words.into()),
        vector: None,
        tables: Vec::new(),
        limit: 0,
        inside: places.to_vec(),
    };
    let hits: Vec<SearchHit> = vault.done_by(who, SEARCH, &query, alpha());
    hits.into_iter().map(|hit| (hit.key, hit.score)).collect()
}

/// `question` asked by a plan whose legs name places of their own: beta, and the world alpha stands in.
fn by_legs_that_name_places(question: &str, places: &[Place]) -> AskArgs {
    let leg = |named: &str, read: &str, place: Place| {
        let inside = [place];
        json!({ "read": read, "named": named, "inside": inside })
    };
    let gather = json!([
        leg("beta", "recall.arm.words", beta()),
        leg("home", "recall.arm.words", home()),
        leg("all", "recall.arm.ranked", home()),
    ]);
    let process = json!({ "Fixed": { "operations": [{ "Blend": {} }], "next": "Return" } });
    let rounds = json!([{ "gather": gather, "process": process }]);
    let plan = json!({ "Written": { "name": "places", "rounds": rounds } });
    AskArgs {
        plan: Some(serde_json::from_value(plan).expect("a plan reads")),
        ..asked(question, Effort::High, places)
    }
}

/// Two vaults that differ only by rows outside alpha. Held to alpha, each verb answers the same in both, to the last bit
/// of every score, whatever it reads by.
#[test]
fn a_row_outside_the_places_named_is_not_served_and_moves_no_count_score_or_walk() {
    let mut pier = None;
    let (mut held, mut everywhere) = (Vec::new(), Vec::new());
    for beside_beta in [true, false] {
        let mut vault = opened_with_links();
        let entity = |key: &RowKey| Id::from_stored(&key.key).expect("an entity's key is its id");
        let heron = node(&mut vault, "a1", "a heron by the weir", alpha());
        let mill = node(&mut vault, "a2", "the old mill", alpha());
        let orchard = node(&mut vault, "a3", "the orchard gate", alpha());
        link(&mut vault, &heron, &mill, alpha());
        let of_mill = entity(&mill);
        let always = Window::ALWAYS;
        let owned = claim_at(
            &mut vault,
            alpha(),
            of_mill,
            "facts.owned_by",
            "Bea",
            "c1",
            always,
        );
        let nest = record_at(&mut vault, "a4", "the mill where a heron nests", alpha());
        if beside_beta {
            // Two ways lead on to the orchard: across a row of beta, and over a link that stands there.
            let between = node(&mut vault, "b1", "heron", beta());
            link(&mut vault, &heron, &between, alpha());
            link(&mut vault, &between, &orchard, alpha());
            link(&mut vault, &heron, &orchard, beta());
            claim_at(
                &mut vault,
                beta(),
                of_mill,
                "facts.seen_by",
                "a heron",
                "c2",
                always,
            );
            record_at(&mut vault, "b2", "a heron and the mill of a heron", beta());
            pier = Some(between);
        }
        // One moment for both vaults: a row's recency is read from it.
        vault.machine.at(1_000_000);
        let seeds = vec![heron.clone(), pier.clone().expect("put in the first vault")];
        let mut answers = |places: &[Place]| {
            let asks = [
                asked("heron", Effort::Light, places),
                asked("heron", Effort::High, places),
                AskArgs {
                    seeds: seeds.clone(),
                    ..asked("quarterly invoices", Effort::Max, places)
                },
                AskArgs {
                    window: Some(TimeWindow::default()),
                    ..asked("", Effort::Light, places)
                },
                by_legs_that_name_places("heron", places),
            ];
            let replies = asks.map(|args| {
                let mut reply = ask_at_alpha(&mut vault, None, &args);
                // A version is of the act that wrote the row, and no act is in two vaults.
                let rows = reply.rows.iter_mut();
                rows.for_each(|row| row.version = of_mill);
                reply
            });
            (
                replies,
                search_at_alpha(&mut vault, None, "heron mill", places),
            )
        };
        let (replies, hits) = answers(&[alpha()]);
        let mut rows = replies.iter().flat_map(|reply| &reply.rows);
        assert!(rows.all(|row| row.place == alpha()), "{replies:?}");
        let served: BTreeSet<&RowKey> = replies[0].rows.iter().map(|row| &row.key).collect();
        let all_of_alpha = BTreeSet::from([&heron, &mill, &orchard, &owned, &nest]);
        assert_eq!(
            served, all_of_alpha,
            "the matches, then the rows nearest now"
        );
        let found: BTreeSet<&RowKey> = hits.iter().map(|(key, _)| key).collect();
        assert_eq!(found, BTreeSet::from([&heron, &mill, &nest]));
        held.push((replies, hits));
        everywhere.push(answers(&[]));
    }
    assert_eq!(held[0], held[1]);
    // The test can tell: held to no place, not one answer is the same in both.
    let [(replies, hits), (without, hits_without)] = &everywhere[..] else {
        panic!("two vaults")
    };
    assert!(
        replies
            .iter()
            .zip(without)
            .all(|(with, without)| with != without)
    );
    assert_ne!(hits, hits_without);
}

/// Where an ask names no place the Setting says where it looks: wherever its asker reads, as before there was one, or
/// inside the place of its act. The places an ask names win, and a word the pack does not know leaves the default.
#[test]
fn an_ask_that_names_no_place_looks_where_the_setting_says() {
    let mut vault = opened();
    let here = record_at(&mut vault, "a1", "a heron by the weir", alpha());
    let there = record_at(&mut vault, "b1", "a heron on the pier", beta());
    let both = BTreeSet::from([here.clone(), there.clone()]);
    let served = |vault: &mut Vault, places: &[Place]| -> BTreeSet<RowKey> {
        let reply = ask_at_alpha(vault, None, &asked("heron", Effort::Light, places));
        reply.rows.into_iter().map(|row| row.key).collect()
    };
    let says = |vault: &mut Vault, word: &'static str| {
        vault.put_setting(keys::INSIDE_DEFAULT, Value::Name(Name::new(word)));
    };
    assert_eq!(served(&mut vault, &[]), both, "nobody set it");
    let hits = search_at_alpha(&mut vault, None, "heron", &[]);
    let found: BTreeSet<RowKey> = hits.into_iter().map(|(key, _)| key).collect();
    assert_eq!(found, both);

    says(&mut vault, "frame_place");
    assert_eq!(served(&mut vault, &[]), BTreeSet::from([here]));
    assert_eq!(served(&mut vault, &[beta()]), BTreeSet::from([there]));
    says(&mut vault, "nowhere");
    assert_eq!(served(&mut vault, &[]), both);
}

/// The asker's Grant stays the boundary. Beta, which the member may not read, answers him as an empty place of his own
/// does, named by itself and beside alpha.
#[test]
fn a_place_the_asker_may_not_read_answers_as_one_that_holds_nothing() {
    let mut vault = opened();
    record_at(&mut vault, "a1", "a heron by the weir", alpha());
    record_at(&mut vault, "b1", "heron", beta());
    let member = vault.let_in("member-a", Some(alpha())).key;
    let empty = Place {
        relationship: Axis::One(id("a place of alpha")),
        ..alpha()
    };
    vault.machine.at(1_000_000);
    let mut answers = |who: Option<KeyHandle>, places: &[Place]| {
        let args = asked("heron", Effort::Medium, places);
        let hits = search_at_alpha(&mut vault, who, "heron", places);
        (ask_at_alpha(&mut vault, who, &args), hits)
    };
    let counted = |(reply, hits): &(Reply, Vec<_>)| (reply.rows.len(), hits.len());
    assert_eq!(
        counted(&answers(None, &[beta()])),
        (1, 1),
        "the Owner reads beta"
    );
    let beta_alone = answers(Some(member), &[beta()]);
    assert_eq!(counted(&beta_alone), (0, 0));
    assert_eq!(beta_alone, answers(Some(member), &[empty]));
    let beside_alpha = answers(Some(member), &[alpha(), beta()]);
    assert_eq!(counted(&beside_alpha), (1, 1));
    assert_eq!(beside_alpha, answers(Some(member), &[alpha()]));
}

/// The loop of an agent stays inside the places its search named: in the rows it continues to, and in those a row was
/// written from.
#[test]
fn a_loop_of_steps_stays_inside_the_places_its_search_named() {
    let mut vault = opened();
    let best = record_at(&mut vault, "a1", "heron", alpha());
    let next = record_at(&mut vault, "a2", "a heron by the weir", alpha());
    let outside = record_at(&mut vault, "b1", "heron", beta());
    let of_best = derived(&mut vault, "d1", "a bird", &best);
    let of_outside = derived(&mut vault, "d2", "another bird", &outside);
    let mut step = |handle: Option<Vec<u8>>, step: Step| {
        let args = postcard::to_allocvec(&StepArgs { handle, step }).expect("plain data");
        let frame = ActInput {
            place: Some(alpha()),
            args,
            ..ActInput::default()
        };
        let answer = vault.call(None, verbs::STEP, frame, alpha());
        let reply: Reply = decode(&done(answer, &verbs::STEP).0);
        let keys: Vec<RowKey> = reply.rows.into_iter().map(|row| row.key).collect();
        (keys, reply.handle)
    };
    let search = AskArgs {
        rows: Some(1),
        ..asked("heron", Effort::Light, &[alpha()])
    };
    let (first, handle) = step(None, Step::Search(search));
    let (second, handle) = step(handle, Step::Continue);
    let (third, handle) = step(handle, Step::Continue);
    assert_eq!(
        [first, second, third],
        [vec![best.clone()], vec![next], vec![]]
    );
    let (inside, handle) = step(handle, Step::Drill { row: of_best });
    let (beyond, _) = step(handle, Step::Drill { row: of_outside });
    assert_eq!((inside, beyond), (vec![best], vec![]));
}
