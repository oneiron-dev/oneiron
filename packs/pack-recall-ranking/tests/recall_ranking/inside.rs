//! The places an ask or a search names (`inside`), and the Setting for an ask that names none: two facets of one world,
//! alpha and beta, and acts at alpha.

use crate::set_up::*;
use core_gate::core_body::part_a::memory::{SEARCH, SearchHit, SearchQuery};
use core_gate::core_body::part_b::grant::{GrantKind, TAKE_BACK, TakeBack};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActInput, Audience};
use core_secret::KeyHandle;
use pack_recall_ranking::effort_plan::Effort;
use pack_recall_ranking::forms::{AskArgs, Mark, Reply, Step, StepArgs, TimeWindow};
use pack_recall_ranking::{keys, verbs};
use proofs_host::linking_pack::{link, node};
use proofs_host::{Reach, Vault, decode, done, log_place, refused};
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

/// Holding `recall.ask` / `recall.step` without live read sight at `input.place` must refuse with
/// `grant.missing_power` rather than answering an empty `Mark::Full` / `no_data`.
#[test]
fn recall_ask_refuses_frame_place_when_memory_read_revoked() {
    let mut vault = opened();
    let kept = record_at(&mut vault, "r1", "a heron by the weir", home());
    let member = vault.let_in("member-revoked", None);
    let holder = Holder::person(member.person);
    vault.give(holder, None, &[verbs::ASK, verbs::STEP], Reach::At(home()));
    let read_grant = vault.give_of_kind(
        holder,
        None,
        &[powers::READ],
        Reach::At(home()),
        GrantKind::Ordinary,
    );

    // While `memory.read` stands, both `recall.ask` and `recall.step` succeed.
    let before = ask_by(&mut vault, Some(member.key), &light("heron"));
    assert_eq!(before.mark, Mark::Full);
    assert_eq!(before.rows.len(), 1);
    assert_eq!(before.rows[0].key, kept);

    let step_search = StepArgs {
        handle: None,
        step: Step::Search(light("heron")),
    };
    let step_frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&step_search).expect("plain data"),
        ..ActInput::default()
    };
    let step_before: Reply = decode(
        &done(
            vault.call(Some(member.key), verbs::STEP, step_frame.clone(), home()),
            &verbs::STEP,
        )
        .0,
    );
    assert!(step_before.handle.is_some());

    // Revoke `memory.read`; member still holds `recall.ask` and `recall.step` at `home()`.
    let take_back = vault.owner_answer(TAKE_BACK, &TakeBack { grant: read_grant }, log_place());
    vault.done_or_confirmed(take_back, &TAKE_BACK);

    let ask_refusal = refused(ask_answer(
        &mut vault,
        Some(member.key),
        &light("heron"),
        home(),
    ));
    assert_eq!(ask_refusal.word, Name::new("grant.missing_power"));
    assert_eq!(
        ask_refusal.why,
        "the readers of this act lack read sight at its place"
    );

    let step_refusal = refused(vault.call(Some(member.key), verbs::STEP, step_frame, home()));
    assert_eq!(step_refusal.word, Name::new("grant.missing_power"));
    assert_eq!(
        step_refusal.why,
        "the readers of this act lack read sight at its place"
    );

    let cont = StepArgs {
        handle: step_before.handle,
        step: Step::Continue,
    };
    let cont_frame = ActInput {
        place: Some(home()),
        args: postcard::to_allocvec(&cont).expect("plain data"),
        ..ActInput::default()
    };
    let cont_refusal = refused(vault.call(Some(member.key), verbs::STEP, cont_frame, home()));
    assert_eq!(cont_refusal.word, Name::new("grant.missing_power"));
}

/// Populated, empty, and nonexistent unauthorized Places produce byte-identical `grant.missing_power`
/// refusals at both the frame-place boundary and `AskArgs::required_places` (zero existence oracle).
#[test]
fn recall_ask_refuses_unauthorized_frame_place_uniformly_without_existence_oracle() {
    let mut vault = opened();
    let allowed = Place {
        facet: Axis::One(id("allowed-facet")),
        ..home()
    };
    let populated = Place {
        facet: Axis::One(id("populated-secret-facet")),
        ..home()
    };
    let empty = Place {
        facet: Axis::One(id("empty-secret-facet")),
        ..home()
    };
    let nonexistent = Place {
        facet: Axis::One(id("never-touched-facet")),
        ..home()
    };
    let nonexistent_world = Place::whole_world(id("never-touched-world"));
    let nonexistent_project = Place {
        facet: Axis::One(id("never-touched-facet-2")),
        project: Axis::One(id("never-touched-project")),
        ..home()
    };

    record_at(&mut vault, "a1", "heron in allowed", allowed);
    record_at(&mut vault, "p1", "heron in populated secret", populated);

    // Member holds `recall.ask` across the whole world, but `memory.read` ONLY at `allowed`.
    let member = vault.let_in("member-oracle", None);
    let holder = Holder::person(member.person);
    vault.give(holder, None, &[verbs::ASK], Reach::At(home()));
    vault.give(holder, None, &[powers::READ], Reach::At(allowed));

    // 1. Frame-place refusal uniformity across populated / empty / nonexistent places.
    let frame_refusals = [populated, empty, nonexistent].map(|place| {
        let r = refused(ask_answer(
            &mut vault,
            Some(member.key),
            &light("heron"),
            place,
        ));
        assert_eq!(r.word, Name::new("grant.missing_power"));
        postcard::to_allocvec(&r).expect("refusal encodes")
    });
    assert_eq!(frame_refusals[0], frame_refusals[1]);
    assert_eq!(frame_refusals[1], frame_refusals[2]);

    // 2. `required_places` refusal uniformity across populated, empty, nonexistent facet,
    //    nonexistent world, and nonexistent project when framed at authorized `allowed`.
    let req_refusals = [
        populated,
        empty,
        nonexistent,
        nonexistent_world,
        nonexistent_project,
    ]
    .map(|place| {
        let args = AskArgs {
            required_places: vec![place],
            ..light("heron")
        };
        let r = refused(ask_answer(&mut vault, Some(member.key), &args, allowed));
        assert_eq!(r.word, Name::new("grant.missing_power"));
        assert_eq!(r.why, "this reader may not read a required target place");
        postcard::to_allocvec(&r).expect("refusal encodes")
    });
    for refusal_bytes in &req_refusals[1..] {
        assert_eq!(&req_refusals[0], refusal_bytes);
    }
}

/// A member holding `recall.ask` at the world and `memory.read` (or a project roster seat) at one
/// subproject succeeds when framed at the world (narrowed to that subproject), and is refused when
/// framed at a sibling subproject.
#[test]
fn recall_ask_allows_world_frame_when_member_reads_subproject() {
    let mut vault = opened();
    let proj_alpha = vault.start_project("subproject-alpha", home().world);
    let proj_beta = vault.start_project("subproject-beta", home().world);
    let r_alpha = record_at(&mut vault, "pa1", "heron in alpha project", proj_alpha);
    let r_beta = record_at(&mut vault, "pb1", "heron in beta project", proj_beta);

    let member = vault.let_in("member-subproj", None);
    let holder = Holder::person(member.person);
    vault.give(holder, None, &[verbs::ASK], Reach::At(home()));
    vault.give(holder, None, &[powers::READ], Reach::At(proj_alpha));

    // Framed at the enclosing world: read sight overlaps `home()`, succeeds narrowed to `proj_alpha`.
    let reply = ask_by(&mut vault, Some(member.key), &light("heron"));
    assert_eq!(reply.mark, Mark::Full);
    assert!(
        reply.rows.iter().all(|row| row.place == proj_alpha),
        "every served row must stay inside proj_alpha: {:?}",
        reply.rows
    );
    let keys: Vec<RowKey> = reply.rows.into_iter().map(|row| row.key).collect();
    assert!(keys.contains(&r_alpha));
    assert!(!keys.contains(&r_beta));

    // Framed directly at sibling subproject `proj_beta`: no overlapping read sight -> refused.
    let refusal = refused(ask_answer(
        &mut vault,
        Some(member.key),
        &light("heron"),
        proj_beta,
    ));
    assert_eq!(refusal.word, Name::new("grant.missing_power"));

    // A project roster member with `recall.ask` at the world retains valid read sight via `scope_of`.
    let roster_member = vault.let_in("roster-subproj", None);
    vault.give(
        Holder::person(roster_member.person),
        None,
        &[verbs::ASK],
        Reach::At(home()),
    );
    vault.seat_on_project(proj_alpha, roster_member.person);
    let roster_reply = ask_by(&mut vault, Some(roster_member.key), &light("heron"));
    assert_eq!(roster_reply.mark, Mark::Full);
    assert!(
        roster_reply.rows.iter().all(|row| row.place == proj_alpha),
        "roster member rows must stay inside proj_alpha: {:?}",
        roster_reply.rows
    );
    let roster_keys: Vec<RowKey> = roster_reply.rows.into_iter().map(|row| row.key).collect();
    assert!(roster_keys.contains(&r_alpha));
    assert!(!roster_keys.contains(&r_beta));
    let roster_refusal = refused(ask_answer(
        &mut vault,
        Some(roster_member.key),
        &light("heron"),
        proj_beta,
    ));
    assert_eq!(roster_refusal.word, Name::new("grant.missing_power"));
}

/// `AskArgs::required_places` enforces strict `All` semantics, live audience meet, cross-world
/// Owner/Admin authorization without `recall.inside_default = frame_place` shrinkage, result
/// narrowing, disjoint `required_places` + `inside` authorized emptiness, and `recall.step` handle
/// preservation.
#[test]
fn recall_ask_required_places_enforces_all_semantics_and_audience_meet() {
    let mut vault = opened();
    let r_alpha = record_at(&mut vault, "a1", "heron in alpha", alpha());
    let r_beta = record_at(&mut vault, "b1", "heron in beta", beta());
    let r_elsewhere = record_at(&mut vault, "e1", "heron in another world", elsewhere());
    let denied_empty = Place {
        facet: Axis::One(id("denied-empty")),
        ..home()
    };

    let member_alpha = vault.let_in("member-alpha", Some(alpha()));
    let member_beta = vault.let_in("member-beta", Some(beta()));

    // 1. Strict `All` semantics: `[allowed, denied]` refuses uniformly regardless of denied content.
    let all_populated = AskArgs {
        required_places: vec![alpha(), beta()],
        ..light("heron")
    };
    let all_empty = AskArgs {
        required_places: vec![alpha(), denied_empty],
        ..light("heron")
    };
    let r1 = refused(ask_answer(
        &mut vault,
        Some(member_alpha.key),
        &all_populated,
        alpha(),
    ));
    let r2 = refused(ask_answer(
        &mut vault,
        Some(member_alpha.key),
        &all_empty,
        alpha(),
    ));
    assert_eq!(r1.word, Name::new("grant.missing_power"));
    assert_eq!(
        postcard::to_allocvec(&r1).expect("refusal encodes"),
        postcard::to_allocvec(&r2).expect("refusal encodes")
    );

    // 2. Audience meet: Owner framed at `home()` with `member_beta` in audience overlaps `home()`
    // at `beta()`, so the frame check passes, while `required_places: [alpha()]` (or `[denied_empty]`)
    // is refused uniformly because the met readers lack sight at `alpha()`.
    let call_with_audience = |vault: &mut Vault, frame_place: Place, args: &AskArgs| {
        let frame = ActInput {
            place: Some(frame_place),
            audience: vec![Audience::Person(member_beta.person.0)],
            args: postcard::to_allocvec(args).expect("plain data"),
            ..ActInput::default()
        };
        vault.call(None, verbs::ASK, frame, frame_place)
    };
    let aud_allowed_pop = AskArgs {
        required_places: vec![alpha()],
        ..light("heron")
    };
    let aud_denied_empty = AskArgs {
        required_places: vec![denied_empty],
        ..light("heron")
    };
    let ar1 = refused(call_with_audience(&mut vault, home(), &aud_allowed_pop));
    let ar2 = refused(call_with_audience(&mut vault, home(), &aud_denied_empty));
    assert_eq!(ar1.word, Name::new("grant.missing_power"));
    assert_eq!(ar1.why, "this reader may not read a required target place");
    assert_eq!(
        postcard::to_allocvec(&ar1).expect("refusal encodes"),
        postcard::to_allocvec(&ar2).expect("refusal encodes")
    );
    // Framing directly at `alpha()` with unauthorized audience refuses at the Gate frame boundary.
    let frame_aud = refused(call_with_audience(&mut vault, alpha(), &light("heron")));
    assert_eq!(frame_aud.word, Name::new("grant.missing_power"));

    // 3. Owner cross-world `[home(), elsewhere()]` succeeds even under `recall.inside_default = frame_place`.
    vault.put_setting(keys::INSIDE_DEFAULT, Value::Name(Name::new("frame_place")));
    let cross_world = AskArgs {
        required_places: vec![home(), elsewhere()],
        ..light("heron")
    };
    let cross_reply = ask(&mut vault, &cross_world);
    assert_eq!(cross_reply.mark, Mark::Full);
    let cross_keys: BTreeSet<RowKey> = cross_reply.rows.into_iter().map(|r| r.key).collect();
    assert_eq!(
        cross_keys,
        BTreeSet::from([r_alpha.clone(), r_beta.clone(), r_elsewhere.clone()])
    );

    // 4. `[alpha()]` narrows results to `alpha()` alone.
    let narrowed_reply = ask(
        &mut vault,
        &AskArgs {
            required_places: vec![alpha()],
            ..light("heron")
        },
    );
    assert_eq!(narrowed_reply.mark, Mark::Full);
    let narrowed_keys: Vec<RowKey> = narrowed_reply.rows.into_iter().map(|r| r.key).collect();
    assert_eq!(narrowed_keys, vec![r_alpha.clone()]);

    // 5. Disjoint `required_places` + `inside` returns authorized empty without leaking rows.
    let disjoint_reply = ask(
        &mut vault,
        &AskArgs {
            required_places: vec![alpha()],
            inside: vec![beta()],
            ..light("heron")
        },
    );
    assert_eq!(disjoint_reply.mark, Mark::Full);
    assert!(disjoint_reply.rows.is_empty());
    assert_eq!(
        disjoint_reply.empty.as_ref().map(|e| e.reason.as_str()),
        Some("no_data")
    );

    // 6. `recall.step` persists `required_places` across `Search` -> `Continue` and narrows to it.
    let r_alpha_2 = record_at(&mut vault, "a2", "heron beside alpha", alpha());
    let step_search = AskArgs {
        rows: Some(1),
        required_places: vec![alpha()],
        ..light("heron")
    };
    let first = step(&mut vault, None, Step::Search(step_search));
    let second = step(&mut vault, first.handle.clone(), Step::Continue);
    let third = step(&mut vault, second.handle.clone(), Step::Continue);
    let step_keys: BTreeSet<RowKey> = first
        .rows
        .into_iter()
        .chain(second.rows)
        .chain(third.rows)
        .map(|r| r.key)
        .collect();
    assert_eq!(step_keys, BTreeSet::from([r_alpha, r_alpha_2]));
}

/// `recall.step` (`Step::Widen`) with a saved plan and unauthorized `required_places` refuses
/// uniformly with `grant.missing_power` BEFORE calling `find(view, core, *version)` or performing
/// any Store/record read.
#[test]
fn widen_with_saved_plan_refuses_unauthorized_required_places_before_reading_store() {
    use core_pack_api::rows::store::{Row, View};
    use pack_recall_ranking::forms::{PlanSaveArgs, PlanSaved};
    use pack_recall_ranking::plan::{Plan, PlanAsked};
    use proofs_host::{Steps, refused_with_receipt};
    use std::sync::{Arc, Mutex};

    struct CountingView<'a> {
        inner: &'a dyn View,
        gets: Arc<Mutex<Vec<RowKey>>>,
        scans: Arc<Mutex<Vec<Name>>>,
    }

    impl View for CountingView<'_> {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.gets.lock().unwrap().push(key.clone());
            self.inner.get(key)
        }

        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.scans.lock().unwrap().push(table.clone());
            self.inner.scan(table, prefix)
        }

        fn seq(&self) -> u64 {
            self.inner.seq()
        }
    }

    let steps = Steps::default();
    let mut vault = opened_with_links_behind(&steps);
    let _r_alpha = record_at(&mut vault, "widen-a1", "heron in alpha", alpha());
    let r_elsewhere = record_at(
        &mut vault,
        "widen-e1",
        "heron in another world",
        elsewhere(),
    );
    let denied_empty = Place {
        facet: Axis::One(id("widen-denied-empty")),
        ..home()
    };

    // Save a real plan at `alpha()` so a member with read sight at `alpha()` COULD read the saved
    // plan's index and `TABLE_RECORD` rows if `widen` reached `of_saved` / `find` before refusing.
    let plan: Plan = serde_json::from_value(json!({
        "name": "widen_saved_plan",
        "rounds": [{
            "gather": [{ "read": "recall.arm.words" }],
            "process": { "Fixed": { "operations": [{ "Cut": { "rows": 1 } }], "next": "Return" } }
        }]
    }))
    .expect("saved plan reads");
    let saved: PlanSaved =
        vault.owner_at(verbs::PLAN_SAVE, &PlanSaveArgs { id: None, plan }, alpha());

    // Owner creates real `recall.step` handles pinned to the saved plan version carrying
    // `required_places = [elsewhere()]` (populated unauthorized world) and `[denied_empty]`
    // (empty unauthorized facet).
    let make_handle = |vault: &mut Vault, target: Place| -> Vec<u8> {
        let ask_args = AskArgs {
            plan: Some(PlanAsked::Saved {
                plan: saved.saved.plan,
                version: None,
            }),
            required_places: vec![target],
            ..light("heron")
        };
        let reply: Reply = vault.owner_at(
            verbs::STEP,
            &StepArgs {
                handle: None,
                step: Step::Search(ask_args),
            },
            alpha(),
        );
        assert_eq!(reply.plan_version, Some(saved.saved.version));
        reply.handle.expect("search step returns handle")
    };
    let handle_elsewhere = make_handle(&mut vault, elsewhere());
    let handle_empty = make_handle(&mut vault, denied_empty);

    // Admit a member who holds `recall.step` and `memory.read` ONLY at `alpha()` (so the frame
    // check at `alpha()` passes, the saved plan at `alpha()` is readable, and `elsewhere()` /
    // `denied_empty` are unauthorized).
    let member = vault.let_in("member-widen-order", None);
    let holder = Holder::person(member.person);
    vault.give(
        holder,
        None,
        &[verbs::STEP, powers::READ],
        Reach::At(alpha()),
    );

    let watch_next_step = |steps: &Steps| -> (Arc<Mutex<Vec<RowKey>>>, Arc<Mutex<Vec<Name>>>) {
        let gets = Arc::new(Mutex::new(Vec::new()));
        let scans = Arc::new(Mutex::new(Vec::new()));
        let g = gets.clone();
        let s = scans.clone();
        steps.next(verbs::STEP, move |call| {
            let watched = CountingView {
                inner: call.view,
                gets: g,
                scans: s,
            };
            call.answer_over(&watched)
        });
        (gets, scans)
    };

    // 1. Unauthorized `required_places = [elsewhere()]`: refuses uniformly with zero Store reads.
    let (gets_pop, scans_pop) = watch_next_step(&steps);
    let (refusal_pop, receipt_pop) = refused_with_receipt(vault.call_at(
        Some(member),
        verbs::STEP,
        &StepArgs {
            handle: Some(handle_elsewhere.clone()),
            step: Step::Widen,
        },
        alpha(),
    ));
    assert_eq!(refusal_pop.word, Name::new("grant.missing_power"));
    assert_eq!(
        refusal_pop.why,
        "this reader may not read a required target place"
    );
    assert!(
        gets_pop.lock().unwrap().is_empty(),
        "Step::Widen must perform zero View::get reads (including saved plan TABLE_RECORD) before refusing unauthorized required_places, saw {:?}",
        *gets_pop.lock().unwrap()
    );
    assert!(
        scans_pop.lock().unwrap().is_empty(),
        "Step::Widen must perform zero View::scan reads before refusing unauthorized required_places, saw {:?}",
        *scans_pop.lock().unwrap()
    );
    if let Some(receipt) = receipt_pop {
        assert_eq!(receipt.word, Some(Name::new("grant.missing_power")));
        assert!(receipt.changed.is_empty());
        assert!(receipt.versions_beside.is_empty());
    }

    // 2. Unauthorized `required_places = [denied_empty]`: byte-identical refusal, zero Store reads.
    let (gets_empty, scans_empty) = watch_next_step(&steps);
    let (refusal_empty, _) = refused_with_receipt(vault.call_at(
        Some(member),
        verbs::STEP,
        &StepArgs {
            handle: Some(handle_empty),
            step: Step::Widen,
        },
        alpha(),
    ));
    assert_eq!(
        postcard::to_allocvec(&refusal_pop).expect("refusal encodes"),
        postcard::to_allocvec(&refusal_empty).expect("refusal encodes")
    );
    assert!(gets_empty.lock().unwrap().is_empty());
    assert!(scans_empty.lock().unwrap().is_empty());

    // 3. Positive control: Owner (who holds read sight at `elsewhere()`) runs `Step::Widen` with
    //    the exact same handle, succeeds, and reads the saved plan's `TABLE_RECORD` row.
    let (gets_owner, _) = watch_next_step(&steps);
    let owner_reply: Reply = vault.owner_at(
        verbs::STEP,
        &StepArgs {
            handle: Some(handle_elsewhere),
            step: Step::Widen,
        },
        alpha(),
    );
    assert_eq!(owner_reply.mark, Mark::Full);
    assert_eq!(
        owner_reply
            .rows
            .into_iter()
            .map(|r| r.key)
            .collect::<Vec<_>>(),
        vec![r_elsewhere]
    );
    assert!(
        gets_owner.lock().unwrap().contains(&saved.saved.row),
        "positive control must observe the saved plan TABLE_RECORD read when authorized"
    );
}
