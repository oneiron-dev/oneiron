//! Real Memory writes, sight, erasure and caller-authorized plan legs.
use core_gate::core_body::part_a::memory::{
    PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput, STATE_CLAIM, StateClaimInput,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::{EntityId, Source, Stake};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::RowKey;
use forms_recall_ranking::{
    ArmAsked, ArmRows, AskArgs, Clock, Decision, Leg, Mark, Next, Operation, Plan, PlanAsked,
    Process, Reply, Round, TimeWindow,
};
use pack_recall_graph::{INPUT_REFUSED, arms::*, body, declaration};
use proofs_host::{Build, LetIn, Reach, Vault, decode, done, openings::at, refused};

const Q: &str = "Kyoto ceramic espresso press";
const RECORD: Name = Name::new("memory.record");

fn world(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("recall_graph.test"), &[label]))
}

fn home() -> Place {
    world(b"home")
}

fn vault() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

fn put(v: &mut Vault, origin: u8, text: &str, place: Place, level: u8) -> RowKey {
    let input = PutRecordInput {
        kind: RECORD,
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level,
        written_from: vec![],
        origin: vec![origin],
        occurred: Some(Moment(100 * origin as u64)),
    };
    v.owner_at(PUT_RECORD, &input, place)
}

fn query() -> ArmAsked {
    ArmAsked {
        question: Q.into(),
        rows: Some(20),
        ..Default::default()
    }
}

fn bits(v: &mut Vault, reader: LetIn, name: Name, asked: &ArmAsked) -> Vec<(RowKey, u32)> {
    let answer = v.call_at(Some(reader), name.clone(), asked, home());
    let rows: ArmRows = decode(&done(answer, &name).0);
    assert!(
        rows.rows
            .iter()
            .all(|r| r.score.is_finite() && r.score > 0.0)
    );
    assert!(
        rows.rows
            .windows(2)
            .all(|w| w[0].score > w[1].score || (w[0].score == w[1].score && w[0].key < w[1].key))
    );
    let unique: std::collections::BTreeSet<_> = rows.rows.iter().map(|r| &r.key).collect();
    assert_eq!(rows.rows.len(), unique.len());
    rows.rows
        .into_iter()
        .map(|r| (r.key, r.score.to_bits()))
        .collect()
}

#[test]
fn all_arms_require_both_read_sight_and_the_verb_and_refuse_bad_bytes() {
    let mut v = vault();
    let reader = v.let_in("reader", Some(home()));
    let blind = v.let_in("no sight", None);
    let no_arm = v.let_in("no arm", None);
    v.give(Holder::person(blind.person), None, &ALL, Reach::At(home()));
    v.give(
        Holder::person(no_arm.person),
        None,
        &[powers::READ],
        Reach::At(home()),
    );
    for name in ALL {
        let asked = query();
        assert!(bits(&mut v, reader, name.clone(), &asked).is_empty());
        for person in [blind, no_arm] {
            let answer = v.call_at(Some(person), name.clone(), &asked, home());
            assert_eq!(
                refused(answer).word.as_str(),
                "grant.missing_power",
                "{name}"
            );
        }
        let mut frame = at(home(), &asked);
        frame.args = vec![255];
        assert_eq!(
            refused(v.owner_frame(name, frame, home())).word,
            INPUT_REFUSED
        );
    }
}

fn public_room() -> (Vault, LetIn) {
    let mut v = vault();
    let reader = v.let_in("visitor", Some(home()));
    for (i, text) in [
        "User: Kyoto ceramic espresso press",
        "Assistant: burr grinder calibration",
        "mountain railway",
        "espresso recipes",
        "tea ceremony in Kyoto",
        "ceramic glaze",
        "garden furniture",
        "Always use a ceramic espresso press in Kyoto",
        "press release",
    ]
    .into_iter()
    .enumerate()
    {
        put(&mut v, i as u8 + 1, text, home(), level::PUBLIC);
    }
    (v, reader)
}

#[test]
fn ft109_held_sealed_and_other_world_adversaries_change_no_score_bit() {
    let (mut a, visitor_a) = public_room();
    let (mut b, visitor_b) = public_room();
    let keeper = b.let_in("keeper", Some(home()));
    let held = put(&mut b, 20, Q, home(), level::PUBLIC);
    let sealed = put(&mut b, 21, Q, home(), level::SEALED);
    let away = put(&mut b, 22, Q, world(b"away"), level::PUBLIC);
    b.hold_rows(
        std::slice::from_ref(&held),
        Readers::named([keeper.person.0]),
    );
    let mut asked = query();
    asked.seeds = vec![held.clone(), sealed, away];
    for name in ALL {
        let clean = bits(&mut a, visitor_a, name.clone(), &query());
        assert!(!clean.is_empty(), "{name}");
        assert_eq!(
            bits(&mut b, visitor_b, name.clone(), &query()),
            clean,
            "{name}"
        );
        assert_eq!(
            bits(&mut b, visitor_b, name.clone(), &asked),
            clean,
            "{name}"
        );
        let visible_seed = clean[0].0.clone();
        let mut from_one = query();
        from_one.seeds = vec![visible_seed.clone()];
        let mut mixed = asked.clone();
        mixed
            .seeds
            .extend([visible_seed.clone(), visible_seed.clone()]);
        let expanded = bits(&mut b, visitor_b, name.clone(), &mixed);
        assert!(expanded.iter().all(|(key, _)| *key != visible_seed));
        assert_eq!(
            expanded,
            bits(&mut a, visitor_a, name.clone(), &from_one),
            "{name}"
        );
    }
    for name in [
        EXACT_LEMMA_FUZZY,
        SUBWORD_NGRAM_BM25,
        DFR_RARE_ANCHOR,
        GRAPH_PPR,
    ] {
        let seen = bits(&mut b, keeper, name.clone(), &query());
        assert!(seen.iter().any(|(key, _)| *key == held), "{name}");
    }
}

#[test]
fn erase_restores_a_fresh_vault_including_graph_and_session_neighbors() {
    let (mut a, visitor_a) = public_room();
    let (mut b, visitor_b) = public_room();
    let key = put(&mut b, 12, Q, home(), level::PUBLIC);
    let verbs = [
        GRAPH_PPR,
        GAR_CORPUS_GRAPH,
        SUBWORD_NGRAM_BM25,
        DFR_RARE_ANCHOR,
        EXACT_LEMMA_FUZZY,
        RM3_LEXICAL_R2,
        EXCHANGE_SESSION_PPR,
    ];
    for name in verbs.clone() {
        assert!(
            bits(&mut b, visitor_b, name, &query())
                .iter()
                .any(|(id, _)| *id == key)
        );
    }
    b.erase(&key, home());
    for name in verbs {
        let expected = bits(&mut a, visitor_a, name.clone(), &query());
        assert_eq!(
            bits(&mut b, visitor_b, name.clone(), &query()),
            expected,
            "{name}"
        );
    }
}

#[test]
fn written_plan_reads_four_arms_and_follows_two_seeded_legs() {
    use pack_recall_ranking as recall;
    let mut v = Vault::open(
        Build::default()
            .with_pack(recall::declaration(), recall::body())
            .with_pack(declaration(), body()),
    );
    v.install(&recall::declaration());
    v.install(&declaration());
    let anchor = put(&mut v, 1, Q, home(), level::PUBLIC);
    let target = put(
        &mut v,
        2,
        "Kyoto ceramic espresso press manual",
        home(),
        level::PUBLIC,
    );
    let first = [
        SUBWORD_NGRAM_BM25,
        DFR_RARE_ANCHOR,
        GRAPH_PPR,
        EXCHANGE_SESSION_PPR,
    ]
    .map(Leg::from);
    let second = [RM3_LEXICAL_R2, GAR_CORPUS_GRAPH].map(|read| Leg {
        seeds: vec![anchor.clone()],
        ..Leg::from(read)
    });
    let process = |next| {
        Process::Fixed(Decision {
            operations: vec![Operation::Blend {
                weights: Default::default(),
            }],
            next,
        })
    };
    let plan = Plan {
        name: "graph".into(),
        rounds: vec![
            Round {
                gather: first.into(),
                process: process(Next::Again {
                    gather: Some(second.into()),
                }),
            },
            Round {
                gather: vec![],
                process: process(Next::Return),
            },
        ],
    };
    let args = AskArgs {
        question: Q.into(),
        inside: vec![home()],
        kinds: vec![RECORD],
        effort: Some("medium".into()),
        plan: Some(PlanAsked::Written(plan)),
        ..Default::default()
    };
    let reply: Reply = v.owner_at(recall::verbs::ASK, &args, home());
    assert_eq!(reply.mark, Mark::Full, "{reply:?}");
    let ran = reply.plan.unwrap();
    assert!(ran.not_run.is_empty(), "{ran:?}");
    assert_eq!(ran.legs.len(), 6);
    for leg in &ran.legs[4..] {
        assert_eq!((leg.round, leg.hits), (2, 1), "{ran:?}");
    }
    for key in [anchor, target] {
        assert!(reply.rows.iter().any(|row| row.key == key));
    }
}

#[test]
fn kinds_places_clocks_seeds_and_both_limits_narrow_the_answer() {
    let mut v = vault();
    let first = put(&mut v, 1, Q, home(), level::PUBLIC);
    let second = put(&mut v, 2, Q, home(), level::PUBLIC);
    put(&mut v, 3, Q, world(b"away"), level::PUBLIC);
    let entity: RowKey = v.owner_at(
        PUT_ENTITY,
        &PutEntityInput {
            kind: Name::new("memory.contact"),
            origin: b"host".to_vec(),
            label: Q.into(),
            fields: Default::default(),
            level: level::PRIVATE,
            written_from: vec![],
        },
        home(),
    );
    let claim: RowKey = v.owner_at(
        STATE_CLAIM,
        &StateClaimInput {
            kind: Name::new("memory.claim"),
            subject: EntityId(Id::from_stored(&entity.key).unwrap()),
            predicate: Name::new("likes"),
            value: Q.into(),
            holds: Window::ALWAYS,
            source: Source::UserStated,
            stake: Stake::Ordinary,
            level: level::PRIVATE,
            written_from: vec![],
            origin: b"favorite".to_vec(),
        },
        home(),
    );
    let mut ask = query();
    ask.inside = vec![world(b"not-here")];
    let mut get = |args: &ArmAsked| -> ArmRows { v.owner_at(EXACT_LEMMA_FUZZY, args, home()) };
    assert!(get(&ask).rows.is_empty());
    ask.inside = vec![home(), world(b"not-here")];
    let all = get(&ask);
    for key in [claim, entity] {
        assert!(all.rows.iter().any(|r| r.key == key));
    }
    ask.kinds = vec![RECORD];
    assert_eq!(get(&ask).rows.len(), 2);
    for clock in [Clock::Occurred, Clock::Either, Clock::Learned, Clock::Both] {
        ask.window = Some(TimeWindow {
            from_ms: Some(100),
            until_ms: Some(200),
            clock,
        });
        let got = get(&ask);
        if matches!(clock, Clock::Occurred | Clock::Either) {
            assert_eq!(got.rows.len(), 1);
            assert_eq!(got.rows[0].key, first);
        } else {
            assert!(got.rows.is_empty());
        }
    }
    // The lab starts at 1,000 ms. Both records were learned after that
    // point, but neither occurred in this window.
    ask.window = Some(TimeWindow {
        from_ms: Some(1000),
        until_ms: None,
        clock: Clock::Learned,
    });
    assert_eq!(get(&ask).rows.len(), 2);
    ask.window = None;
    ask.rows = Some(1);
    assert!(get(&ask).stopped_at_limit);
    ask.seeds = vec![first];
    let rest = get(&ask);
    assert_eq!(rest.rows[0].key, second);
    assert!(!rest.stopped_at_limit);
    ask.rows = None;
    ask.seeds.clear();
    ask.with.insert("max_corpus".into(), "1".into());
    let cut = get(&ask);
    assert_eq!(cut.rows.len(), 1);
    assert!(cut.stopped_at_limit);
    ask.question = "  ".into();
    assert_eq!(get(&ask), ArmRows::default());
}

#[test]
fn fix_hold_dfr_stopword_lemma_alignment() {
    let mut v = vault();
    let reader = v.let_in("reader", Some(home()));
    let accountable = put(&mut v, 1, "accountable", home(), level::PUBLIC);
    let _think = put(&mut v, 2, "think", home(), level::PUBLIC);

    for q in [
        "What do others think about accountability?",
        "Who wanted to think about accountability?",
        "Is yours to think about accountability?",
        "Telling me to think about accountability?",
    ] {
        let asked = ArmAsked {
            question: q.into(),
            rows: Some(10),
            ..Default::default()
        };
        let hits = bits(&mut v, reader, DFR_RARE_ANCHOR, &asked);
        assert!(
            hits.iter().any(|(key, _)| *key == accountable),
            "expected accountable in DFR Gate hits for {q:?}: {hits:?}"
        );
        assert_eq!(
            hits[0].0, accountable,
            "expected accountable to rank #1 for {q:?}: {hits:?}"
        );
    }
}

#[test]
fn fix_hold_temporal_strata_limit_flag_and_seeds() {
    let mut v = vault();
    let reader = v.let_in("reader", Some(home()));
    let mut keys = Vec::with_capacity(85);
    for i in 1..=85u8 {
        let text = format!("Kyoto milestone {i} cohort{} plan", i % 8);
        keys.push(put(&mut v, i, &text, home(), level::PUBLIC));
    }

    let mut run = |rows: Option<u32>, seeds: Vec<RowKey>| -> ArmRows {
        let asked = ArmAsked {
            question: "Kyoto milestone plan".into(),
            rows,
            seeds,
            ..Default::default()
        };
        let answer = v.call_at(Some(reader), TEMPORAL_STRATA_PPR, &asked, home());
        let got: ArmRows = decode(&done(answer, &TEMPORAL_STRATA_PPR).0);
        assert!(
            got.rows
                .iter()
                .all(|r| r.score.is_finite() && r.score > 0.0)
        );
        assert!(got.rows.windows(2).all(|w| w[0].score > w[1].score));
        let unique: std::collections::BTreeSet<_> = got.rows.iter().map(|r| &r.key).collect();
        assert_eq!(got.rows.len(), unique.len());
        got
    };

    let default_ans = run(None, vec![]);
    assert_eq!(default_ans.rows.len(), 64);
    assert!(default_ans.stopped_at_limit);

    let explicit_72 = run(Some(72), vec![]);
    assert_eq!(explicit_72.rows.len(), 72);
    assert!(explicit_72.stopped_at_limit);

    let explicit_120 = run(Some(120), vec![]);
    assert_eq!(explicit_120.rows.len(), 85);
    assert!(!explicit_120.stopped_at_limit);

    let seeds: Vec<RowKey> = keys[..10].to_vec();
    let seed_set: std::collections::BTreeSet<_> = seeds.iter().collect();

    let seeded_64 = run(Some(64), seeds.clone());
    assert_eq!(seeded_64.rows.len(), 64);
    assert!(seeded_64.stopped_at_limit);
    assert!(seeded_64.rows.iter().all(|r| !seed_set.contains(&r.key)));

    let seeded_75 = run(Some(75), seeds.clone());
    assert_eq!(seeded_75.rows.len(), 75);
    assert!(!seeded_75.stopped_at_limit);
    assert!(seeded_75.rows.iter().all(|r| !seed_set.contains(&r.key)));
}
