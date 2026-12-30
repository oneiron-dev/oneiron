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
use pack_recall_physics::{INPUT_REFUSED, arms::*, body, declaration};
use proofs_host::{Build, LetIn, Reach, Vault, decode, done, openings::at, refused};

const Q: &str = "Kyoto ceramic espresso press";
const RECORD: Name = Name::new("memory.record");

fn world(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new("recall_physics.test"), &[label]))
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
        with: [("dim".into(), "128".into())].into(),
        ..Default::default()
    }
}

fn bits(v: &mut Vault, reader: LetIn, name: Name, asked: &ArmAsked) -> Vec<(RowKey, u32)> {
    let answer = v.call_at(Some(reader), name.clone(), asked, home());
    let rows: ArmRows = decode(&done(answer, &name).0);
    rows.rows
        .into_iter()
        .map(|r| (r.key, r.score.to_bits()))
        .collect()
}

#[test]
fn all_arms_require_both_read_sight_and_the_verb_and_refuse_bad_bytes() {
    let mut v = vault();
    let key = put(&mut v, 1, Q, home(), level::PUBLIC);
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
        let found = bits(&mut v, reader, name.clone(), &asked);
        assert_eq!(found[0].0, key, "{name}");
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
        Q,
        "burr grinder calibration",
        "mountain railway",
        "espresso recipes",
        "tea ceremony in Kyoto",
        "ceramic glaze",
        "garden furniture",
        "new calendar",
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
        let seen = bits(&mut b, keeper, name.clone(), &query());
        assert!(seen.iter().any(|(key, _)| *key == held), "{name}");
    }
}

#[test]
fn erase_restores_a_fresh_vault_including_whitening_and_ridge() {
    let (mut a, visitor_a) = public_room();
    let (mut b, visitor_b) = public_room();
    let key = put(&mut b, 12, Q, home(), level::PUBLIC);
    for name in ALL {
        assert!(
            bits(&mut b, visitor_b, name, &query())
                .iter()
                .any(|(id, _)| *id == key)
        );
    }
    b.erase(&key, home());
    for name in ALL {
        let expected = bits(&mut a, visitor_a, name.clone(), &query());
        assert_eq!(
            bits(&mut b, visitor_b, name.clone(), &query()),
            expected,
            "{name}"
        );
    }
}

#[test]
fn written_plan_reads_three_arms_and_follows_two_seeded_legs() {
    check_plan([PHYS_EMBED, PHYS_MAXSIM, PHYSICS_TRIBAND]);
}

#[test]
fn written_plan_reads_phys_embed_and_both_local_ridges() {
    check_plan([PHYS_EMBED, LOCAL_RIDGE_QPROJ, CAUSAL_CHOL_RIDGE]);
}

fn check_plan(reads: [Name; 3]) {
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
    let first = reads.clone().map(Leg::from);
    let second = [PHYSICS_SEEDED, PHYS_PRF_R2].map(|read| Leg {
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
        name: "physics".into(),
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
    assert_eq!(ran.legs.len(), 5);
    for (leg, read) in ran.legs.iter().zip(reads) {
        assert_eq!(leg.leg, read.as_str());
        assert!(leg.hits > 0, "{ran:?}");
    }
    for leg in &ran.legs[3..] {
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
    ask.inside = vec![home()];
    let mut get = |args: &ArmAsked| -> ArmRows { v.owner_at(PHYS_EMBED, args, home()) };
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
}

#[test]
fn visible_seeds_never_return_and_local_ridges_report_cuts() {
    let mut v = vault();
    let seed = put(&mut v, 1, Q, home(), level::PUBLIC);
    let other = put(&mut v, 2, Q, home(), level::PUBLIC);
    let mut asked = query();
    asked.inside = vec![home()];
    asked.kinds = vec![RECORD];
    asked.rows = Some(1);
    asked.seeds = vec![seed.clone(), seed];
    for name in ALL {
        let rest: ArmRows = v.owner_at(name.clone(), &asked, home());
        assert_eq!(rest.rows.len(), 1, "{name}");
        assert_eq!(rest.rows[0].key, other, "{name}");
        assert!(!rest.stopped_at_limit, "{name}");
    }
    asked.seeds.clear();
    for name in [LOCAL_RIDGE_QPROJ, CAUSAL_CHOL_RIDGE] {
        let limited: ArmRows = v.owner_at(name.clone(), &asked, home());
        assert!(limited.stopped_at_limit);
        let mut capped = asked.clone();
        capped.rows = None;
        capped.with.insert("max_corpus".into(), "1".into());
        let cut: ArmRows = v.owner_at(name, &capped, home());
        assert_eq!(cut.rows.len(), 1);
        assert!(cut.stopped_at_limit);
    }
}
