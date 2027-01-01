//! WEB-N2. A paid read can only be replayed by its own Act.

use super::*;
use crate::effect::OfItsAct;
use crate::effect::paid::{FirstAnswer, PaidRead, paid_read_admit, paid_read_landed, paid_read_of};
use core_pack_api::FarAnswer;
use mail::search;
use proofs_harness::proptest::collection::vec;
use proofs_harness::proptest::prelude::{BoxedStrategy, Strategy};
use proofs_harness::used_once::{UsedOnce, at_most_one};
use proofs_harness::{Held, claim, hold};

fn gate_that_searches(script: &Arc<Script>) -> Gate {
    let mut g = gate(script);
    mail::allow_search(&mut g);
    g
}

fn act(call: &str) -> ActHeader {
    header(call, MAIL_SEND, Origin::Host)
}

fn ask(g: &mut Gate, h: &ActHeader, act: OfItsAct<'_>, req: &[u8]) -> Result<Vec<u8>, Refusal> {
    let read = mail::read(g, h, act, 0, req, 100)?;
    assert!(read.paid);
    Ok(read.answer)
}

fn paid_row(g: &Gate, call: &str) -> PaidRead {
    paid_read_of(&g.store.snapshot(), &CallId(id(call))).expect("the act's paid read")
}

#[test]
fn a_first_answer_is_handed_to_its_own_act_and_its_own_request_alone() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let request = search(b"grey herons");
    let first = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("sent");
    let again = ask(&mut g, &act("act"), OfItsAct::default(), &request).expect("handed again");
    assert_eq!((again, script.sends()), (first, 1));
    let of_eve = ActHeader {
        actor: person("eve"),
        ..act("act")
    };
    let hers = ask(&mut g, &of_eve, OfItsAct::default(), &request).expect_err("another actor");
    assert_eq!(hers.word, crate::words::CALL_ID_REUSED);
    let other = search(b"night herons");
    let second = ask(&mut g, &act("act"), OfItsAct::default(), &other).expect_err("a second read");
    assert_eq!(second.word, words::TOO_MANY_REQUESTS, "one act pays once");
    assert_eq!(script.sends(), 1);
}

#[test]
fn the_hold_of_an_act_that_paid_for_a_read_is_not_given_back_when_its_request_fails() {
    for (status, paid_charge, ends, expected_charged, expected_reported) in [
        (200, Some(7), HoldState::Spent, 7, Some(7)),
        (200, None, HoldState::Spent, 50, None),
        (402, Some(7), HoldState::GivenBack, 0, None),
    ] {
        let answer = FarAnswer {
            status,
            ..Default::default()
        };
        let read = SendOutcome::Sent {
            answer: answer.encode(),
        };
        let failed = SendOutcome::Failed {
            why: "no route".into(),
        };
        let script = Script::new().on_send(vec![read, failed]);
        let mut g = gate_that_searches(&script);
        let (hold, reservation) = reserve(&mut g, "act", 50, 50);
        let of_the_act = OfItsAct {
            hold: Some(hold),
            ..OfItsAct::default()
        };
        ask(&mut g, &act("act"), of_the_act, &search(b"grey herons")).expect("answered");
        assert_eq!(
            paid_row(&g, "act").hold,
            Some(hold),
            "it went on the act's hold"
        );
        let facts = JournalFacts {
            paid_charge,
            ..JournalFacts::default()
        };
        journal_act(
            &mut g,
            &act("act"),
            &[request(b"hello")],
            Some(hold),
            &facts,
            110,
        );
        tick(&mut g, 1_000);
        let outcome = intent(&g, key("act", 0)).outcome;
        assert!(
            matches!(outcome, Some(IntentOutcome::Failed { .. })),
            "{outcome:?}"
        );
        assert_eq!(
            hold_state(&g, &hold),
            ends,
            "the read was answered {status}"
        );
        let row = core_line::read_hold_row(&g.store.snapshot(), &hold).expect("hold row");
        assert_eq!(
            (row.charged, row.reported),
            (expected_charged, expected_reported),
            "status={status} paid_charge={paid_charge:?}"
        );
        if ends == HoldState::Spent && paid_charge == Some(7) {
            let here = ThisMachine {
                machine: MachineId(g.machine),
                machines: &g.folded.machine,
            };
            let rest = HoldRequest {
                amount: 43,
                held_for: HeldFor::Act(id("remainder")),
                ..reservation
            };
            assert!(
                matches!(
                    core_line::hold(&g.store.snapshot(), &here, &rest, Cap::AtMost(50), None),
                    Ok(HoldAnswer::Held { .. })
                ),
                "43 of 50 must be released after settling at 7"
            );
        }
    }
}

#[test]
fn pending_paid_read_rejects_unrelated_act_and_preserves_first_answer() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let own = act("reserved");
    let req_digest = id("own-request");
    let of_the_act = OfItsAct {
        act_request: Some(req_digest),
        ..OfItsAct::default()
    };
    ask(&mut g, &own, of_the_act, &search(b"herons")).expect("sent");
    let view = g.store.snapshot();
    let admit = |verb: &Name, actor, digest| {
        paid_read_admit(
            &view,
            &own.call,
            verb,
            actor,
            own.for_whom,
            own.place,
            digest,
        )
    };
    admit(&own.verb, own.actor, req_digest).expect("same act admitted");
    for (verb, actor, req) in [
        (Name::new("mail.other"), own.actor, Some(req_digest)),
        (own.verb.clone(), person("eve"), Some(req_digest)),
        (own.verb.clone(), own.actor, Some(id("other-request"))),
        (own.verb.clone(), own.actor, None),
    ] {
        if let Some(req_id) = req {
            let err = admit(&verb, actor, req_id).expect_err("unrelated act rejected");
            assert_eq!(err.word, crate::words::CALL_ID_REUSED);
        }
        let noop = paid_read_landed(&view, &own.call, &verb, actor, own.for_whom, own.place, req);
        assert!(
            noop.is_empty(),
            "unrelated act must not clear pending paid answer"
        );
    }
    assert!(matches!(
        paid_row(&g, "reserved").answer,
        Some(FirstAnswer::AtHand { .. })
    ));
}

// Guards against a paid answer staying after its act lands or its source row is erased.
#[test]
fn the_first_answer_leaves_its_row_when_the_act_lands_and_with_an_erased_row_it_was_made_from() {
    let script = Script::new();
    let mut g = gate_that_searches(&script);
    let read = core_line::hold_key(&hold_for(&mut g, "a row to read"));
    let version = g
        .store
        .snapshot()
        .get(&read)
        .expect("a stored row")
        .version();
    let made_from = [(read.clone(), version)];
    let of_the_act = OfItsAct {
        read: &made_from,
        ..OfItsAct::default()
    };
    let request = search(b"grey herons");
    let left = |g: &Gate, call: &str| paid_row(g, call).answer;
    let kept = Some(FirstAnswer::NotKept { status: 200 });
    let lands = act("lands");
    ask(&mut g, &lands, OfItsAct::default(), &request).expect("sent");
    ask(&mut g, &act("made from it"), of_the_act, &request).expect("sent");
    let landed = paid_read_landed(
        &g.store.snapshot(),
        &lands.call,
        &lands.verb,
        lands.actor,
        lands.for_whom,
        lands.place,
        None,
    );
    commit_rows(&mut g, landed, 200);
    assert_eq!(left(&g, "lands"), kept);
    assert!(matches!(
        left(&g, "made from it"),
        Some(FirstAnswer::AtHand { .. })
    ));
    let swept = crate::effect::drop_kept_of_row(&g.store.snapshot(), &read);
    commit_rows(&mut g, swept, 210);
    assert_eq!(left(&g, "made from it"), kept);
}

struct PaidReadOfOneAct;

struct Asked(Gate, Arc<Script>);

impl std::fmt::Debug for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a far side asked {} times", self.1.sends())
    }
}

impl UsedOnce for PaidReadOfOneAct {
    type Held = Asked;
    type Taker = (bool, bool);
    type Outcome = Vec<u8>;

    fn fresh() -> Asked {
        let answers = (0..16).map(|n| SendOutcome::Sent {
            answer: framed(format!("answer {n}").as_bytes()),
        });
        let script = Script::new().on_send(answers.collect());
        Asked(gate_that_searches(&script), script)
    }

    fn takers() -> BoxedStrategy<(bool, bool)> {
        use proofs_harness::proptest::prelude::any;
        (any::<bool>(), any::<bool>()).boxed()
    }

    fn take(Asked(g, _): &mut Asked, (ada, herons): &(bool, bool)) -> Option<Vec<u8>> {
        let told = ActHeader {
            actor: person(if *ada { "ada" } else { "eve" }),
            ..act("act")
        };
        let request = search(if *herons { b"herons" } else { b"egrets" });
        let answer = ask(g, &told, OfItsAct::default(), &request);
        answer.ok()
    }
}

proofs_harness::join!(h3_the_paid_read_of_one_act: at_most_one::<PaidReadOfOneAct>());

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ends {
    NeverLeft,
    Unknown,
    Answered(u16),
}

impl Ends {
    fn any() -> BoxedStrategy<Ends> {
        let all = [
            Ends::NeverLeft,
            Ends::Unknown,
            Ends::Answered(200),
            Ends::Answered(429),
        ];
        proofs_harness::proptest::sample::select(all.to_vec()).boxed()
    }

    fn outcome(self) -> SendOutcome {
        match self {
            Ends::NeverLeft => SendOutcome::Failed {
                why: "no route".into(),
            },
            Ends::Unknown => SendOutcome::Unknown,
            Ends::Answered(status) => SendOutcome::Sent {
                answer: FarAnswer {
                    status,
                    ..Default::default()
                }
                .encode(),
            },
        }
    }
}

fn at_most_one_request_is_charged() -> Held {
    let cases = (vec(Ends::any(), 8), 1..8usize);
    hold("H3 used once", cases, |(ends, runs)| {
        let script = Script::new().on_send(ends.iter().map(|end| end.outcome()).collect());
        let mut g = gate_that_searches(&script);
        let request = search(b"grey herons");
        for _ in 0..runs {
            let before = script.sends();
            let answer = ask(&mut g, &act("act"), OfItsAct::default(), &request);
            let asked = &ends[..script.sends()];
            let reached: Vec<&Ends> = asked
                .iter()
                .filter(|end| **end != Ends::NeverLeft)
                .collect();
            claim(reached.len() <= 1, "a second request reached the far side")?;
            let status = answer.map(|far| FarAnswer::read(&far).expect("its form").status);
            match reached.first() {
                Some(Ends::Answered(first)) => claim(status == Ok(*first), "another answer")?,
                Some(_) => claim(status.is_err(), "an answer nobody gave")?,
                None => claim(script.sends() == before + 1, "an unsent read was not tried")?,
            }
        }
        Ok(())
    })
}

proofs_harness::join!(h3_one_request_of_an_act_is_charged: at_most_one_request_is_charged());
