use crate::g1::{at, call, call_framed, done, quiet_tick, refused, with_packs};
use crate::laboratory::{Pack, declared, decode, encode, grant_of, pack_of, table, world, writes};
use crate::open::vault_place;
use crate::{CallId, Gate, judge};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{
    ActInput, Answer, PortAnswer, PortCall, PortDecl, PortOperation, Reach, ShownTo,
};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};

const BOARD: Name = Name::new("board");
const NOTE: Name = Name::new("board.note");
const PLATFORM: Name = Name::new("board.platform");
const ENCODE: Name = Name::new("board.platform.encode");
const SEND: Name = Name::new("board.send");
const RELAY: Name = Name::new("board.relay");
const SHOW_ENCODE: Name = Name::new("board.show_encode");
const SHOW_COUNT: Name = Name::new("board.show_count");
const COUNT: Name = Name::new("board.count");
const DEEP_COUNT: Name = Name::new("board.deep_count");

fn home() -> Place {
    world("board")
}

fn count(view: &dyn View) -> Answer {
    let n = view.scan(&core_rows::memory::TABLE_RECORD, b"").len();
    Answer {
        output: format!("{n} records").into_bytes(),
        ..Answer::default()
    }
}

fn board() -> Pack {
    let mut d = declared(BOARD, &[]);
    let operation = PortOperation::new(ENCODE, Reach::Inside, BOARD, BOARD);
    d.ports_offered
        .push(PortDecl::new(PLATFORM, BOARD, BOARD).with(operation));
    let shown = |mut verb: core_pack_api::VerbDecl| {
        verb.shows_to = ShownTo::Input {
            people: true,
            contacts: true,
        };
        verb
    };
    d.verbs = vec![
        writes(&BOARD, &SEND).calling(PLATFORM, ENCODE),
        shown(writes(&BOARD, &SHOW_ENCODE).calling(PLATFORM, ENCODE)),
        shown(writes(&BOARD, &SHOW_COUNT)),
        shown(writes(&BOARD, &DEEP_COUNT)),
        writes(&BOARD, &COUNT),
    ];
    d.grant_asked
        .powers
        .extend([COUNT, SHOW_COUNT, powers::READ]);
    pack_of(d, |run| {
        if *run.verb == COUNT {
            return Ok(count(run.view));
        }
        if *run.verb == DEEP_COUNT || *run.verb == SHOW_COUNT {
            let nested = if *run.verb == DEEP_COUNT {
                SHOW_COUNT
            } else {
                COUNT
            };
            return run.relay(&nested, &ActInput::default().encode());
        }
        let text: String = run.args();
        let send = |filler: &'static str| {
            let port = PortCall::new(PLATFORM, ENCODE).filled_by(Name::new(filler));
            run.core.call_port(&port, text.as_bytes(), None)
        };
        if *run.verb == SEND {
            // Attempt beta even when disabled. Alpha must retain its ordinal across retries.
            let _ = send("beta");
        }
        match send("alpha") {
            PortAnswer::Answered(answer) => Err(Refusal::new(
                Name::new("board.refused_after_the_answer"),
                String::from_utf8(answer).unwrap(),
            )),
            PortAnswer::DoneNotAtHand(why) => Ok(Answer {
                output: format!("not at hand: {why:?}").into_bytes(),
                ..Answer::default()
            }),
            PortAnswer::Refused(refusal) => Err(refusal),
            other => panic!("unexpected port answer {other:?}"),
        }
    })
}

fn filler(pack: &'static str) -> Pack {
    let name = Name::new(pack);
    let mark = Name::parse(&format!("{pack}.mark")).unwrap();
    let encode = Name::parse(&format!("{pack}.encode")).unwrap();
    let mut d = declared(name.clone(), &[]);
    d.kinds.push(table(&mark));
    let mut entry = writes(&name, &encode).filling(PLATFORM, ENCODE);
    entry.input = BOARD;
    entry.output = BOARD;
    d.verbs.push(entry);
    d.ports_filled.push(PLATFORM);
    d.grant_asked.powers.extend([encode, powers::READ]);
    pack_of(d, move |run| {
        let text = String::from_utf8(decode::<ActInput>(run.input).args).unwrap();
        if text == "count" {
            return Ok(count(run.view));
        }
        let key = RowKey::by_id(mark.clone(), run.cx.act);
        let row = Draft::of(key, mark.clone(), run.cx.place, &text);
        Ok(Answer {
            batch: Batch::new().put(row),
            output: text.into_bytes(),
            ..Answer::default()
        })
    })
}

fn said(answer: crate::CallAnswer) -> String {
    String::from_utf8(done(answer).0).unwrap()
}

fn record(gate: &mut Gate, ms: u64) {
    let record = crate::laboratory::stated_record("private record", "record 1");
    done(call(
        gate,
        "a record",
        "memory.put_record",
        &record,
        home(),
        at(ms),
    ));
}

// Legacy rows ended before the optional answer and seed. Preserve both byte layouts.
#[test]
fn a_waiting_row_written_before_the_handed_answer_reads_as_before() {
    use crate::call::waiting::Handed;
    use crate::call::{FrozenActor, FrozenOrigin, WaitingAct};
    use proofs_harness::proptest::{collection::vec, prelude::*, test_runner::TestRunner};
    let id = |what: &[u8]| Id::of(Purpose::new("test.gate.fill"), &[what]);
    let check = |input: Vec<u8>, answer: Vec<u8>, seed: [u8; 32], read_bytes: bool| {
        let plain = WaitingAct {
            call: CallId::of(&[b"outer"]),
            verb: RELAY,
            input,
            place: home(),
            at: home(),
            actor: FrozenActor::Machine(id(b"a machine")),
            for_whom: None,
            origin: FrozenOrigin::Host,
            request: id(b"a request"),
            inner: judge::held_of(CallId::of(&[b"inner"])),
            inner_dropped: None,
            handed: None,
            random: None,
        };
        let mut before = encode(&(
            &plain.call,
            &plain.verb,
            &plain.input,
            plain.place,
            plain.at,
            &plain.actor,
            plain.for_whom,
            &plain.origin,
            plain.request,
            plain.inner,
            &plain.inner_dropped,
        ));
        assert_eq!(decode::<WaitingAct>(&before), plain);
        before.push(0);
        assert_eq!(encode(&plain), before, "only the absent-answer tag is new");

        let source = (id(b"a source"), home(), core_rows::scope::Moment(7), 1);
        let carried = Handed {
            answer,
            read: vec![(RowKey::new(NOTE, b"a note".to_vec()), id(b"its version"))],
            sources: Some(vec![source]),
            read_bytes,
        };
        for handed in [None, Some(carried)] {
            for random in [None, Some(seed)] {
                let row = WaitingAct {
                    handed: handed.clone(),
                    random,
                    ..plain.clone()
                };
                assert_eq!(decode::<WaitingAct>(&encode(&row)), row);
            }
        }
    };
    check(b"in".to_vec(), b"the answer".to_vec(), [7; 32], false);
    let bytes = || vec(any::<u8>(), 0..260);
    let cases = (bytes(), bytes(), any::<[u8; 32]>(), any::<bool>());
    TestRunner::new(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })
    .run(&cases, |(input, answer, seed, read_bytes)| {
        check(input, answer, seed, read_bytes);
        Ok(())
    })
    .unwrap();
}

#[test]
fn g1_a_done_fill_found_again_is_judged_with_the_outer_audience_as_it_stands_now() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = with_packs(&dir, &[board(), filler("alpha")]);
    let second = crate::g1::second_person(&mut gate);
    let mut give = grant_of(second.holder(), &[powers::READ]);
    give.reach = core_grant::Reach::At(home());
    done(call(
        &mut gate,
        "allow",
        "grant.give",
        &give,
        vault_place(),
        at(1_500),
    ));
    record(&mut gate, 1_550);
    let shown = |gate: &mut Gate, ms: u64| {
        let args = encode(&"count");
        call_framed(
            gate,
            "shown to the second person",
            &SHOW_ENCODE,
            ActInput {
                audience: vec![core_pack_api::Audience::Person(second.person.0)],
                args,
                ..ActInput::default()
            },
            home(),
            at(ms),
        )
    };
    let first = refused(shown(&mut gate, 2_000));
    assert!(
        first.why.ends_with("1 records"),
        "the second person may see the record, and the filler's answer was made from it: {first}"
    );

    let list: crate::core_body::part_b::grant::Shown = postcard::from_bytes(
        &done(call(
            &mut gate,
            "show",
            "grant.show",
            &(),
            vault_place(),
            at(2_040),
        ))
        .0,
    )
    .expect("Grant's own list");
    let person = second.holder();
    for (grant, _) in list
        .grants
        .into_iter()
        .filter(|(g, state)| g.holder == person && *state == core_grant::GrantState::Standing)
    {
        done(call(
            &mut gate,
            &format!("take back {:?}", grant.id),
            "grant.take_back",
            &core_grant::fold::TakeBack { grant: grant.id },
            vault_place(),
            at(2_050),
        ));
    }
    let again = said(shown(&mut gate, 2_100));
    assert!(
        again.contains("not at hand"),
        "the done fill's answer was handed into an answer shown to someone who may no longer see what it was made from: {again}"
    );
}

#[test]
fn g1_a_call_refused_at_the_door_takes_its_number_so_a_later_fill_is_not_done_twice() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = with_packs(&dir, &[board(), filler("alpha"), filler("beta")]);
    let marks = |gate: &Gate, pack: &str| {
        let kind = Name::parse(&format!("{pack}.mark")).unwrap();
        gate.store.snapshot().scan(&kind, b"").len()
    };
    let retry = |gate: &mut Gate, ms| {
        let r = refused(call(
            gate,
            "two fillers",
            SEND.as_str(),
            &"mark",
            home(),
            at(ms),
        ));
        assert_eq!(r.word, Name::new("board.refused_after_the_answer"));
    };
    done(call(
        &mut gate,
        "off",
        "pack.switch_off",
        &Name::new("beta"),
        vault_place(),
        at(1_500),
    ));
    quiet_tick(&mut gate, 1_550);
    retry(&mut gate, 2_000);
    assert_eq!(
        (marks(&gate, "alpha"), marks(&gate, "beta")),
        (1, 0),
        "beta is off, alpha did the work"
    );
    done(call(
        &mut gate,
        "on",
        "pack.switch_on",
        &Name::new("beta"),
        vault_place(),
        at(2_100),
    ));
    quiet_tick(&mut gate, 2_150);
    retry(&mut gate, 2_200);
    assert_eq!(marks(&gate, "beta"), 1);
    assert_eq!(
        marks(&gate, "alpha"),
        1,
        "alpha's fill was done a second time when the act ran again"
    );
}

#[test]
fn g1_a_called_verbs_origin_keeps_its_audience_and_its_depth_through_the_frozen_form() {
    use crate::call::FrozenOrigin;
    use crate::types::Origin;
    let outer = CallId::of(&[b"the outer act"]);
    let audience = vec![core_pack_api::Audience::Contact(Id::of(
        Purpose::new("test.gate.fill"),
        &[b"a contact"],
    ))];
    let carrying = Origin::Nested {
        outer,
        chain: Vec::new(),
        fills: None,
        in_fill: 3,
        audience: audience.clone(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 0,
    };
    let stored =
        postcard::to_allocvec(&FrozenOrigin::freeze(&carrying)).expect("the frozen origin encodes");
    let thawed = postcard::from_bytes::<FrozenOrigin>(&stored)
        .expect("and reads")
        .thaw();
    assert!(
        matches!(&thawed, Origin::Nested { outer: o, fills: None, in_fill: 3, audience: a, .. } if *o == outer && *a == audience),
        "{thawed:?}"
    );
    let plain = Origin::Nested {
        outer,
        chain: Vec::new(),
        fills: None,
        in_fill: 0,
        audience: Vec::new(),
        bound: Vec::new(),
        read: Vec::new(),
        carried: None,
        ordinal: 0,
    };
    assert_eq!(
        FrozenOrigin::freeze(&plain),
        FrozenOrigin::Nested {
            outer,
            chain: Vec::new()
        },
        "nothing carried: the case that stood before"
    );
}

// Guards against a verb two levels down reading rows for a person the outer caller excluded.
#[test]
fn g1_the_outer_acts_audience_narrows_the_view_of_a_verb_two_levels_down() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = with_packs(&dir, &[board(), filler("alpha")]);
    record(&mut gate, 1_500);
    let contact = core_pack_api::Audience::Contact(Id::of(
        Purpose::new("test.gate.fill"),
        &[b"a contact with no scope"],
    ));
    let shown = |gate: &mut Gate, name: &str, audience: Vec<core_pack_api::Audience>, ms: u64| {
        said(call_framed(
            gate,
            name,
            &DEEP_COUNT,
            ActInput {
                audience,
                ..ActInput::default()
            },
            home(),
            at(ms),
        ))
    };
    assert_eq!(
        shown(&mut gate, "to its caller alone", Vec::new(), 2_000),
        "1 records"
    );
    assert_eq!(
        shown(&mut gate, "to a contact", vec![contact], 2_100),
        "0 records",
        "the inner verb's view was not narrowed by the outer audience"
    );
}
