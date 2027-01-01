//! The places an ask or a search names (`inside`), and the Setting for an ask that names none: two facets of one world,
//! alpha and beta, and acts at alpha.

use crate::memory::claim_input;
use crate::set_up::*;
use core_gate::core_body::part_a::memory::{SEARCH, STATE_CLAIM, SearchHit, SearchQuery};
use core_pack_api::Audience;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use core_secret::KeyHandle;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{AskArgs, Mark, Reply, Step, StepArgs, TimeWindow};
use pack_recall_ranking::{keys, verbs};
use proofs_host::linking_pack::{link, node};
use proofs_host::{Reach, Vault, decode, done, openings::at, refused, refused_with_receipt};
use serde_json::json;
use std::collections::BTreeSet;

fn id(name: &str) -> Id {
    Id::of(Purpose::new("recall.inside_test"), &[name.as_bytes()])
}

fn facet(label: &str) -> Place {
    Place {
        facet: Axis::One(id(label)),
        ..home()
    }
}

fn alpha() -> Place {
    facet("alpha")
}
fn beta() -> Place {
    facet("beta")
}

fn asked(question: &str, effort: Effort, places: &[Place]) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some(effort.name().into()),
        rows: Some(20),
        inside: places.to_vec(),
        ..AskArgs::default()
    }
}

fn ask_at_alpha(vault: &mut Vault, who: Option<KeyHandle>, args: &AskArgs) -> Reply {
    decode(&done(ask_answer(vault, who, args, alpha()), &verbs::ASK).0)
}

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
        let claim = claim_input(of_mill, "facts.owned_by", "Bea", "c1");
        let owned: RowKey = vault.owner_at(STATE_CLAIM, &claim, alpha());
        let nest = record_at(&mut vault, "a4", "the mill where a heron nests", alpha());
        if beside_beta {
            // Two ways lead on to the orchard: across a row of beta, and over a link that stands there.
            let between = node(&mut vault, "b1", "heron", beta());
            link(&mut vault, &heron, &between, alpha());
            link(&mut vault, &between, &orchard, alpha());
            link(&mut vault, &heron, &orchard, beta());
            let claim = claim_input(of_mill, "facts.seen_by", "a heron", "c2");
            let _: RowKey = vault.owner_at(STATE_CLAIM, &claim, beta());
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
                // Independent vaults assign distinct row versions to the same facts.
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

#[test]
fn a_loop_of_steps_stays_inside_the_places_its_search_named() {
    let mut vault = opened();
    let best = record_at(&mut vault, "a1", "heron", alpha());
    let next = record_at(&mut vault, "a2", "a heron by the weir", alpha());
    let outside = record_at(&mut vault, "b1", "heron", beta());
    let of_best = derived(&mut vault, "d1", "a bird", &best);
    let of_outside = derived(&mut vault, "d2", "another bird", &outside);
    let mut step = |handle: Option<Vec<u8>>, step: Step| {
        let reply: Reply = vault.owner_at(verbs::STEP, &StepArgs { handle, step }, alpha());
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

const MISSING: Name = Name::new("grant.missing_power");
const NO_FRAME: &str = "the readers of this act lack read sight at its place";
const NO_TARGET: &str = "this reader may not read a required target place";

fn required(places: &[Place]) -> AskArgs {
    AskArgs {
        required_places: places.to_vec(),
        ..light("heron")
    }
}

#[track_caller]
fn denial(answer: core_gate::types::CallAnswer, why: &str) -> Vec<u8> {
    let r = refused(answer);
    assert_eq!(r.word, MISSING);
    assert_eq!(r.why, why);
    postcard::to_allocvec(&r).unwrap()
}

#[test]
fn recall_ask_refuses_frame_place_when_memory_read_revoked() {
    let mut v = opened();
    let kept = record(&mut v, "r1", "a heron by the weir");
    let member = v.let_in("member-revoked", None);
    let holder = Holder::person(member.person);
    v.give(holder, None, &[verbs::ASK, verbs::STEP], Reach::At(home()));
    let grant = v.grant(holder, None, &[powers::READ], Reach::At(home()));
    let args = light("heron");
    let reply = ask_by(&mut v, Some(member.key), &args);
    assert_eq!(reply.mark, Mark::Full);
    assert_eq!(served(&reply), [&kept]);
    let search = StepArgs {
        handle: None,
        step: Step::Search(args.clone()),
    };
    let before = v.call_at(Some(member), verbs::STEP, &search, home());
    let first: Reply = decode(&done(before, &verbs::STEP).0);
    assert!(first.handle.is_some());
    let next = StepArgs {
        handle: first.handle,
        step: Step::Continue,
    };
    v.take_back(grant);
    denial(v.call_at(Some(member), verbs::ASK, &args, home()), NO_FRAME);
    for step in [search, next] {
        denial(
            v.call_at(Some(member), verbs::STEP, &step, home()),
            NO_FRAME,
        );
    }
}

#[test]
fn recall_ask_refuses_unauthorized_frame_place_uniformly_without_existence_oracle() {
    let mut v = opened();
    let allowed = facet("allowed");
    let populated = facet("populated");
    record_at(&mut v, "a1", "heron in allowed", allowed);
    record_at(&mut v, "p1", "heron in populated secret", populated);
    let member = v.let_in("member-oracle", None);
    let holder = Holder::person(member.person);
    v.give(holder, None, &[verbs::ASK], Reach::At(home()));
    v.give(holder, None, &[powers::READ], Reach::At(allowed));
    let denied = [populated, facet("empty"), facet("untouched")];
    let frames = denied.map(|p| {
        denial(
            v.call_at(Some(member), verbs::ASK, &light("heron"), p),
            NO_FRAME,
        )
    });
    assert!(frames.iter().all(|r| *r == frames[0]));
    let world = Place::whole_world(id("untouched-world"));
    let project = Place {
        project: Axis::One(id("untouched-project")),
        ..facet("other")
    };
    let mut targets = denied.into_iter().chain([world, project]).map(|p| {
        denial(
            v.call_at(Some(member), verbs::ASK, &required(&[p]), allowed),
            NO_TARGET,
        )
    });
    let first = targets.next().unwrap();
    for target in targets {
        assert_eq!(target, first);
    }
}

#[test]
fn recall_ask_allows_world_frame_when_member_reads_subproject() {
    let mut v = opened();
    let a = v.start_project("subproject-alpha", home().world);
    let b = v.start_project("subproject-beta", home().world);
    let here = record_at(&mut v, "pa1", "heron in alpha project", a);
    let there = record_at(&mut v, "pb1", "heron in beta project", b);
    for role in ["member", "roster"] {
        let reader = v.let_in(role, None);
        let holder = Holder::person(reader.person);
        v.give(holder, None, &[verbs::ASK], Reach::At(home()));
        if role == "member" {
            v.give(holder, None, &[powers::READ], Reach::At(a));
        } else {
            v.seat_on_project(a, reader.person);
        }
        let reply = ask_by(&mut v, Some(reader.key), &light("heron"));
        assert_eq!(reply.mark, Mark::Full);
        assert!(reply.rows.iter().all(|r| r.place == a));
        assert!(served(&reply).contains(&&here));
        assert!(!served(&reply).contains(&&there));
        denial(
            v.call_at(Some(reader), verbs::ASK, &light("heron"), b),
            NO_FRAME,
        );
    }
}

#[test]
fn recall_ask_required_places_enforces_all_semantics_and_audience_meet() {
    let mut v = opened();
    let a = record_at(&mut v, "a1", "heron in alpha", alpha());
    let b = record_at(&mut v, "b1", "heron in beta", beta());
    let away = record_at(&mut v, "e1", "heron in another world", elsewhere());
    let empty = facet("denied-empty");
    let who = v.let_in("member-alpha", Some(alpha()));
    let audience = v.let_in("member-beta", Some(beta()));
    let [populated, vacant] = [beta(), empty].map(|p| {
        let args = required(&[alpha(), p]);
        denial(v.call_at(Some(who), verbs::ASK, &args, alpha()), NO_TARGET)
    });
    assert_eq!(populated, vacant);
    let mut heard = |frame, args: &AskArgs| {
        let mut input = at(frame, args);
        input.audience.push(Audience::Person(audience.person.0));
        v.owner_frame(verbs::ASK, input, frame)
    };
    let [populated, vacant] =
        [alpha(), empty].map(|p| denial(heard(home(), &required(&[p])), NO_TARGET));
    assert_eq!(populated, vacant);
    denial(heard(alpha(), &light("heron")), NO_FRAME);

    v.put_setting(keys::INSIDE_DEFAULT, Value::Name(Name::new("frame_place")));
    let cross = ask(&mut v, &required(&[home(), elsewhere()]));
    assert_eq!(cross.mark, Mark::Full);
    assert_eq!(
        served(&cross).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([&a, &b, &away])
    );
    let mut args = required(&[alpha()]);
    let narrow = ask(&mut v, &args);
    assert_eq!(narrow.mark, Mark::Full);
    assert_eq!(served(&narrow), [&a]);
    let disjoint = ask(
        &mut v,
        &AskArgs {
            inside: vec![beta()],
            ..args.clone()
        },
    );
    assert_eq!(disjoint.mark, Mark::Full);
    assert!(disjoint.rows.is_empty());
    assert_eq!(disjoint.empty.unwrap().reason, "no_data");

    let a2 = record_at(&mut v, "a2", "heron beside alpha", alpha());
    args.rows = Some(1);
    let mut handle = None;
    let mut seen = Vec::new();
    for action in [Step::Search(args), Step::Continue, Step::Continue] {
        let page = step(&mut v, handle, action);
        seen.extend(page.rows.into_iter().map(|r| r.key));
        handle = page.handle;
    }
    assert_eq!(seen.len(), 2);
    assert_eq!(
        seen.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([a, a2])
    );
}

#[test]
fn widen_with_saved_plan_refuses_unauthorized_required_places_before_reading_store() {
    use core_pack_api::rows::store::{Row, View};
    use pack_recall_ranking::plan::PlanAsked;
    use proofs_host::Steps;
    use std::sync::{Arc, Mutex};

    struct Watched<'a> {
        inner: &'a dyn View,
        reads: &'a Mutex<Vec<Option<RowKey>>>,
    }
    impl View for Watched<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.reads.lock().unwrap().push(Some(key.clone()));
            self.inner.get(key)
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.reads.lock().unwrap().push(None);
            self.inner.scan(table, prefix)
        }
        fn seq(&self) -> u64 {
            self.inner.seq()
        }
    }
    let steps = Steps::default();
    let mut v = opened_with_links_behind(&steps);
    record_at(&mut v, "widen-a1", "heron in alpha", alpha());
    let away = record_at(&mut v, "widen-e1", "heron in another world", elsewhere());
    let saved = save_plan(
        &mut v,
        None,
        None,
        words_plan("widen_saved_plan", 1),
        alpha(),
    );
    let [populated, empty] = [elsewhere(), facet("denied-empty")].map(|target| {
        let plan = PlanAsked::Saved {
            plan: saved.plan,
            version: None,
        };
        let args = AskArgs {
            plan: Some(plan),
            ..required(&[target])
        };
        let search = StepArgs {
            handle: None,
            step: Step::Search(args),
        };
        let reply: Reply = v.owner_at(verbs::STEP, &search, alpha());
        assert_eq!(reply.plan_version, Some(saved.version));
        reply.handle.unwrap()
    });
    let member = v.let_in("member-widen-order", None);
    v.give(
        Holder::person(member.person),
        None,
        &[verbs::STEP, powers::READ],
        Reach::At(alpha()),
    );
    let mut widen = |reader, handle| {
        let reads = Arc::new(Mutex::new(Vec::new()));
        let log = reads.clone();
        steps.next(verbs::STEP, move |call| {
            call.answer_over(&Watched {
                inner: call.view,
                reads: &log,
            })
        });
        let args = StepArgs {
            handle: Some(handle),
            step: Step::Widen,
        };
        let answer = v.call_at(reader, verbs::STEP, &args, alpha());
        let accesses = reads.lock().unwrap().clone();
        (answer, accesses)
    };
    let [full, vacant] = [populated.clone(), empty].map(|handle| {
        let (answer, reads) = widen(Some(member), handle);
        let (r, receipt) = refused_with_receipt(answer);
        assert!(reads.is_empty(), "{reads:?}");
        assert_eq!(r.word, MISSING);
        assert_eq!(r.why, NO_TARGET);
        if let Some(receipt) = receipt {
            assert_eq!(receipt.word, Some(MISSING));
            assert!(receipt.changed.is_empty() && receipt.versions_beside.is_empty());
        }
        postcard::to_allocvec(&r).unwrap()
    });
    assert_eq!(full, vacant);
    let (answer, reads) = widen(None, populated);
    let reply: Reply = decode(&done(answer, &verbs::STEP).0);
    assert_eq!(reply.mark, Mark::Full);
    assert_eq!(served(&reply), [&away]);
    assert!(reads.contains(&Some(saved.row)));
}
