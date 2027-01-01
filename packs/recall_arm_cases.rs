// Both packs exercise the same Gate contract with their own verbs and corpora.
use core_gate::core_body::part_a::memory::{PUT_ENTITY, PUT_RECORD, PutRecordInput, STATE_CLAIM};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{
    Holder, powers,
    roles::{DELEGATE, MEMBER, STEWARD},
};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{CompiledBody, FileDecl, FormNames, VerbMark};
use forms_recall_ranking::{
    ArmAsked, ArmRows, AskArgs, Clock, Decision, Leg, Mark, Next, Operation, Plan, PlanAsked,
    Process, Reply, Round, TimeWindow, names,
};
use pack::{INPUT_REFUSED, RowAccessMeta, ViewerSight, arms::*, body, declaration};
use proofs_host::{
    Build, LetIn, MillisecondALook, Reach, Vault, decode, done, openings::at, refused,
};
use std::collections::BTreeSet;
use std::sync::Arc;

const Q: &str = "Kyoto ceramic espresso press";
const GRINDER: &str = "Kyoto ceramic burr grinder espresso calibration";
const RECORD: Name = Name::new("memory.record");

#[test]
fn every_arm_declares_a_sighted_read() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    assert_eq!(body().pin(), d.pin());
    assert_eq!(d.files, [FileDecl::of("PACK.md", PACK_TEXT)]);
    assert_eq!(d.verbs.len(), ARM_COUNT);
    let prefix = format!("{}.arm.", pack::PACK);
    for verb in &d.verbs {
        assert!(verb.name.as_str().starts_with(&prefix));
        assert_eq!(
            (&verb.input, &verb.output),
            (&names::ARM_ASKED, &names::ARM_ROWS)
        );
        assert!(verb.answer_not_kept);
        assert!(
            d.verb_marks
                .contains(&(verb.name.clone(), VerbMark::RequiresReadSight))
        );
        for role in [MEMBER, STEWARD, DELEGATE] {
            assert!(
                d.words
                    .role_presets
                    .iter()
                    .any(|p| p.role == role && p.powers.contains(&verb.name))
            );
        }
    }
    let mut walker = FormNames::default();
    pack::forms(&mut walker);
    assert_eq!(walker.against(&d), Ok(2));
}

fn world(label: &[u8]) -> Place {
    Place::whole_world(Id::of(Purpose::new(TEST_PURPOSE), &[label]))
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
    let row = PutRecordInput {
        level,
        occurred: Some(Moment(100 * u64::from(origin))),
        ..memory::record_input([origin], text)
    };
    v.owner_at(PUT_RECORD, &row, place)
}

fn public_room() -> (Vault, LetIn) {
    let mut v = vault();
    let reader = v.let_in("visitor", Some(home()));
    for (i, text) in ROOM.iter().enumerate() {
        put(&mut v, i as u8 + 1, text, home(), level::PUBLIC);
    }
    (v, reader)
}

fn read(v: &mut Vault, reader: LetIn, name: Name, args: &ArmAsked) -> ArmRows {
    let out = v.call_at(Some(reader), name.clone(), args, home());
    let answer: ArmRows = decode(&done(out, &name).0);
    let rows = &answer.rows;
    assert!(
        rows.iter().all(|r| r.score.is_finite() && r.score > 0.0),
        "{name}"
    );
    let ids: BTreeSet<_> = rows.iter().map(|r| &r.key).collect();
    assert_eq!(ids.len(), rows.len(), "{name}");
    assert!(
        rows.windows(2)
            .all(|w| w[0].score > w[1].score || (w[0].score == w[1].score && w[0].key < w[1].key)),
        "{name}"
    );
    answer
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
        assert_eq!(
            read(&mut v, reader, name.clone(), &query()),
            ArmRows::default()
        );
        for person in [blind, no_arm] {
            let answer = v.call_at(Some(person), name.clone(), &query(), home());
            assert_eq!(
                refused(answer).word.as_str(),
                "grant.missing_power",
                "{name}"
            );
        }
        let mut bad = at(home(), &query());
        bad.args = vec![255];
        assert_eq!(
            refused(v.owner_frame(name, bad, home())).word,
            INPUT_REFUSED
        );
    }
}

#[test]
fn deadline_returns_a_cut_instead_of_partial_scores() {
    let build = Build::default().with_pack(declaration(), body());
    let mut v = Vault::open(build.opening_with(|opening| {
        opening.ports.steady = Some(Arc::new(MillisecondALook::default()));
    }));
    v.install(&declaration());
    let mut ask = query();
    ask.seeds.push(put(&mut v, 1, Q, home(), level::PUBLIC));
    for i in 2..=9 {
        put(&mut v, i, Q, home(), level::PUBLIC);
    }
    let mut run = |ms| {
        let mut frame = at(home(), &ask);
        frame.deadline_ms = Some(ms);
        let bytes = done(v.owner_frame(TIMED_ARM, frame, home()), &TIMED_ARM).0;
        decode::<ArmRows>(&bytes)
    };
    for ms in [1, 6] {
        let cut = run(ms);
        assert!(cut.rows.is_empty() && cut.stopped_at_limit);
    }
    let completed = run(3_600_000);
    assert!(!completed.rows.is_empty() && !completed.stopped_at_limit);
}

#[test]
fn ft109_held_sealed_and_other_world_adversaries_change_no_score_bit() {
    let (mut clean, visitor) = public_room();
    let (mut dirty, outsider) = public_room();
    let keeper = dirty.let_in("keeper", Some(home()));
    let held = put(&mut dirty, 20, Q, home(), level::PUBLIC);
    let sealed = put(&mut dirty, 21, Q, home(), level::SEALED);
    let away = put(&mut dirty, 22, Q, world(b"away"), level::PUBLIC);
    dirty.hold_rows(
        std::slice::from_ref(&held),
        Readers::named([keeper.person.0]),
    );
    let hidden = ArmAsked {
        seeds: vec![held.clone(), sealed, away],
        ..query()
    };
    for name in ALL {
        let mut expected = |ask: &ArmAsked| read(&mut clean, visitor, name.clone(), ask);
        let mut observed = |ask: &ArmAsked| read(&mut dirty, outsider, name.clone(), ask);
        let baseline = expected(&query());
        assert!(!baseline.rows.is_empty(), "{name}");
        // Positive finite scores compare equal only when all bits agree.
        for ask in [&query(), &hidden] {
            assert_eq!(observed(ask), baseline, "{name}");
        }
        let seed = &baseline.rows[0].key;
        let mut mixed = hidden.clone();
        mixed.seeds.extend([seed.clone(), seed.clone()]);
        let got = observed(&mixed);
        assert!(got.rows.iter().all(|row| &row.key != seed), "{name}");
        let visible = ArmAsked {
            seeds: vec![seed.clone()],
            ..query()
        };
        assert_eq!(got, expected(&visible), "{name}");
    }
    for name in KEEPER_ARMS {
        let seen = read(&mut dirty, keeper, name.clone(), &query());
        assert!(seen.rows.iter().any(|r| r.key == held), "{name}");
    }
}

#[test]
fn erased_scores_match_a_clean_room() {
    let (mut clean, a) = public_room();
    let (mut dirty, b) = public_room();
    let key = put(&mut dirty, 12, Q, home(), level::PUBLIC);
    for arm in ERASE_ARMS {
        let seen = read(&mut dirty, b, arm.clone(), &query());
        assert!(seen.rows.iter().any(|r| r.key == key), "{arm}");
    }
    dirty.erase(&key, home());
    for arm in ERASE_ARMS {
        assert_eq!(
            read(&mut dirty, b, arm.clone(), &query()),
            read(&mut clean, a, arm.clone(), &query()),
            "{arm}"
        );
    }
}
#[test]
fn kinds_places_clocks_seeds_and_both_limits_narrow_the_answer() {
    let arm = SCOPE_ARM;
    let mut v = vault();
    let first = put(&mut v, 1, Q, home(), level::PUBLIC);
    let second = put(&mut v, 2, Q, home(), level::PUBLIC);
    put(&mut v, 3, Q, world(b"away"), level::PUBLIC);
    let contact = memory::entity(Name::new("memory.contact"), "host", Q);
    let entity: RowKey = v.owner_at(PUT_ENTITY, &contact, home());
    let fact = memory::claim_input(
        Id::from_stored(&entity.key).unwrap(),
        "likes",
        Q,
        "favorite",
    );
    let claim: RowKey = v.owner_at(STATE_CLAIM, &fact, home());
    let mut ask = query();
    let mut get = |args: &ArmAsked| -> ArmRows { v.owner_at(arm.clone(), args, home()) };
    ask.inside = vec![world(b"not-here")];
    assert!(get(&ask).rows.is_empty());
    ask.inside.push(home());
    let all = get(&ask);
    for key in [claim, entity] {
        assert!(all.rows.iter().any(|r| r.key == key));
    }
    ask.inside = vec![home()];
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
    assert_eq!(rest.rows.len(), 1);
    assert_eq!(rest.rows[0].key, second);
    assert!(!rest.stopped_at_limit);
    ask.rows = None;
    ask.seeds.clear();
    ask.with.insert("max_corpus".into(), "1".into());
    let cut = get(&ask);
    assert_eq!(cut.rows.len(), 1);
    assert!(cut.stopped_at_limit);
    ask.question = "   ".into();
    assert_eq!(get(&ask), ArmRows::default());
}

fn check_plan(name: &str, first: &[Name], second: [Name; 2]) {
    use pack_recall_ranking as recall;
    let build = Build::default()
        .with_pack(recall::declaration(), recall::body())
        .with_pack(declaration(), body());
    let mut v = Vault::open(build);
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
    let follow = second.clone().map(|read| Leg {
        seeds: vec![anchor.clone()],
        ..Leg::from(read)
    });
    let round = |gather, next| Round {
        gather,
        process: Process::Fixed(Decision {
            operations: vec![Operation::Blend {
                weights: Default::default(),
            }],
            next,
        }),
    };
    let plan = Plan {
        name: name.into(),
        rounds: vec![
            round(
                first.iter().cloned().map(Leg::from).collect(),
                Next::Again {
                    gather: Some(follow.into()),
                },
            ),
            round(vec![], Next::Return),
        ],
    };
    let ask = AskArgs {
        question: Q.into(),
        inside: vec![home()],
        kinds: vec![RECORD],
        effort: Some("medium".into()),
        plan: Some(PlanAsked::Written(plan)),
        ..Default::default()
    };
    let reply: Reply = v.owner_at(recall::verbs::ASK, &ask, home());
    assert_eq!(reply.mark, Mark::Full, "{reply:?}");
    let ran = reply.plan.unwrap();
    assert!(ran.not_run.is_empty(), "{ran:?}");
    assert_eq!(ran.legs.len(), first.len() + 2);
    for (leg, read) in ran.legs.iter().zip(first) {
        assert_eq!(leg.leg, read.as_str());
        assert!(leg.hits > 0, "{ran:?}");
    }
    for (leg, read) in ran.legs[first.len()..].iter().zip(&second) {
        assert_eq!(leg.leg, read.as_str());
        assert_eq!((leg.round, leg.hits), (2, 1), "{ran:?}");
    }
    for key in [anchor, target] {
        assert!(reply.rows.iter().any(|r| r.key == key));
    }
}

fn viewer() -> ViewerSight {
    ViewerSight {
        place_id: 7,
        max_level: 1,
        reader_id: 42,
        allowed_writer_mask: 1,
    }
}

fn row(id: &str) -> RowAccessMeta {
    RowAccessMeta {
        id: id.into(),
        place_id: 7,
        level: 1,
        held: false,
        readers: vec![],
        writer_class: 0,
        timestamp: 0,
        text: GRINDER.into(),
    }
}

#[test]
fn partition_sight_and_exact_erase_match_a_clean_room_bit_for_bit() {
    let bits = |v: &Index| {
        index_scores(v, &viewer()).map(|hits| {
            hits.into_iter()
                .map(|(id, s)| (id, s.to_bits()))
                .collect::<Vec<_>>()
        })
    };
    let mut rows = vec![row("mill")];
    rows.extend((1..10).map(|i| RowAccessMeta {
        text: format!("coffee beans espresso {i}"),
        ..row(&format!("public-{i}"))
    }));
    let clean = bits(&Index::build(&rows, 128, 8));
    assert!(clean.iter().all(|hits| !hits.is_empty()));
    rows.extend([
        RowAccessMeta {
            held: true,
            readers: vec![999],
            ..row("held")
        },
        RowAccessMeta {
            level: 2,
            ..row("higher")
        },
        RowAccessMeta {
            place_id: 6,
            ..row("other")
        },
        RowAccessMeta {
            writer_class: 1,
            ..row("writer")
        },
        RowAccessMeta {
            writer_class: 64,
            ..row("invalid")
        },
        RowAccessMeta {
            text: "  ".into(),
            ..row("blank")
        },
    ]);
    let mixed = Index::build(&rows, 128, 8);
    assert_eq!(clean, bits(&mixed));
    let keeper = ViewerSight {
        reader_id: 999,
        ..viewer()
    };
    assert!(
        mixed
            .search_for_viewer(&keeper, GRINDER, 20)
            .iter()
            .any(|(id, _)| id == "held")
    );
    for duplicates in 1..=2 {
        rows.push(row("temporary"));
        let mut changed = Index::build(&rows, 128, 8);
        let dirty = bits(&changed);
        assert_ne!(clean, dirty);
        for hits in dirty {
            assert!(hits.iter().any(|(id, _)| id == "temporary"), "{duplicates}");
        }
        assert!(ERASE(&mut changed, "temporary"));
        assert!(!ERASE(&mut changed, "temporary"));
        assert_eq!(clean, bits(&changed));
    }
    let mut one = Index::build(&[row("only")], 128, 8);
    assert!(ERASE(&mut one, "only"));
    assert!(bits(&one).iter().all(Vec::is_empty));
}

// Preserve order and occurrence times in numerical fixtures, including duplicate text.
fn fill(
    v: &mut Vault,
    rows: impl IntoIterator<Item = (Place, String, Option<Moment>)>,
) -> Vec<RowKey> {
    use core_pack_api::rows::memory::{RecordBody, RecordId, Writer, WriterClass, record_key};
    use core_pack_api::rows::store::{Batch, Change, Draft, Stamp};
    use proofs_host::models;
    let rows: Vec<_> = rows.into_iter().collect();
    let mut keys: Vec<_> = (0..rows.len() as u32)
        .map(|i| record_key(RecordId::of(&[&i.to_be_bytes()])))
        .collect();
    keys.sort_unstable();
    let stamp = Stamp {
        who: v.owner_person().0,
        when: Moment(v.now()),
        ..models::stamp("recall arms")
    };
    let mut batch = Batch::new();
    for (key, (place, text, occurred)) in keys.iter().zip(rows) {
        let record = RecordBody {
            text,
            fields: Default::default(),
            writer: Writer {
                id: stamp.who,
                class: WriterClass::Human,
            },
            source: Source::UserStated,
            level: level::PRIVATE,
            occurred,
        };
        batch = batch.put(Draft::of(key.clone(), RECORD, place, &record));
    }
    v.close();
    {
        let (_store, mut writer) = v.machine.closed_store_with_writer();
        writer.apply(Change::from_batch(batch, &stamp)).unwrap();
    }
    v.reopen();
    keys
}
